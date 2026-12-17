use chrono::Timelike;
use crate::db::Database;
use crate::models::{Calendar, Event, EventUrgency, Recurrence, ThemeConfig, Todo};
use crate::sync::caldav::{SyncAccountConfig, SyncEngine, SyncMode};
use crate::sync::ical;
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use slint::{Color, ModelRc, SharedString, VecModel};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

slint::include_modules!();

/// 日程时间范围校验：非全天日程必须具有严格递增的开始/结束时间。
fn is_valid_event_time_range(
    start: chrono::NaiveDateTime,
    end: chrono::NaiveDateTime,
    all_day: bool,
) -> bool {
    if all_day {
        end.date() >= start.date()
    } else {
        end > start
    }
}

#[cfg(test)]
mod event_time_validation_tests {
    use super::is_valid_event_time_range;
    use chrono::{NaiveDate, NaiveTime};

    fn dt(day: u32, hour: u32, minute: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
            .and_time(NaiveTime::from_hms_opt(hour, minute, 0).unwrap())
    }

    #[test]
    fn rejects_end_time_before_start_on_same_day() {
        assert!(!is_valid_event_time_range(dt(17, 15, 0), dt(17, 10, 0), false));
    }

    #[test]
    fn rejects_equal_start_and_end_for_timed_event() {
        assert!(!is_valid_event_time_range(dt(17, 10, 0), dt(17, 10, 0), false));
    }

    #[test]
    fn accepts_valid_cross_day_event() {
        assert!(is_valid_event_time_range(dt(17, 23, 0), dt(18, 1, 0), false));
    }

    #[test]
    fn all_day_event_uses_date_range_only() {
        assert!(is_valid_event_time_range(dt(17, 0, 0), dt(17, 0, 0), true));
        assert!(!is_valid_event_time_range(dt(18, 0, 0), dt(17, 0, 0), true));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedSyncConfig {
    provider: String,
    server_url: String,
    username: String,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum MainTab {
    Calendar,
    Todos,
    SyncAndBackup,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum CalendarSubView {
    Month,
    Week,
    Day,
    Year,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum TodoSortBy {
    Priority,
    DueDate,
    Calendar,
}

#[derive(Debug, Clone)]
pub struct ImportProgressState {
    pub active: bool,
    pub stage: String,
    pub current: usize,
    pub total: usize,
    pub finished_message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SyncProgressState {
    pub active: bool,
    pub stage: String,
    pub finished_message: Option<String>,
}

struct AppState {
    db: Database,
    calendars: Vec<Calendar>,
    events: Vec<Event>,
    todos: Vec<Todo>,
    active_tab: MainTab,
    sub_view: CalendarSubView,
    selected_date: NaiveDate,
    search_query: String,
    todo_sort: TodoSortBy,
    show_completed_todos: bool,
    editing_event_id: Option<String>,
    editing_todo_id: Option<String>,
    theme: ThemeConfig,
    sync_config: SyncAccountConfig,
    sync_mode: SyncMode,
    status_message: String,
    import_state: Arc<Mutex<ImportProgressState>>,
    sync_state: Arc<Mutex<SyncProgressState>>,
}

impl AppState {
    fn new(startup_notes: Vec<String>) -> anyhow::Result<Self> {
        let db = Database::open()?;
        let calendars = db.list_calendars().unwrap_or_default();
        let events = db.list_events().unwrap_or_default();
        let todos = db.list_todos().unwrap_or_default();
        let theme = ThemeConfig::default();
        let sync_config = Self::load_sync_config();

        let status_message = if startup_notes.is_empty() {
            "本地离线数据库与中文字体已就绪".into()
        } else {
            format!("启动提示：{}", startup_notes.join(" | "))
        };

        Ok(Self {
            db,
            calendars,
            events,
            todos,
            active_tab: MainTab::Calendar,
            sub_view: CalendarSubView::Month,
            selected_date: Local::now().date_naive(),
            search_query: String::new(),
            todo_sort: TodoSortBy::Priority,
            show_completed_todos: true,
            editing_event_id: None,
            editing_todo_id: None,
            theme,
            sync_mode: SyncMode::Merge,
            sync_config,
            status_message,
            import_state: Arc::new(Mutex::new(ImportProgressState {
                active: false,
                stage: String::new(),
                current: 0,
                total: 0,
                finished_message: None,
            })),
            sync_state: Arc::new(Mutex::new(SyncProgressState {
                active: false,
                stage: String::new(),
                finished_message: None,
            })),
        })
    }

    fn load_sync_config() -> SyncAccountConfig {
        let default_cfg = SyncAccountConfig {
            provider: "CalDAV".into(),
            server_url: "https://caldav.example.com/dav/".into(),
            username: String::new(),
            token_or_password: String::new(),
        };
        let path = Database::sync_config_path();
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(saved) = serde_json::from_str::<PersistedSyncConfig>(&raw) {
                return SyncAccountConfig {
                    provider: if saved.provider.is_empty() {
                        "CalDAV".into()
                    } else {
                        saved.provider
                    },
                    server_url: saved.server_url,
                    username: saved.username,
                    token_or_password: String::new(),
                };
            }
        }
        default_cfg
    }

    fn save_sync_config(&self) {
        let path = Database::sync_config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let persisted = PersistedSyncConfig {
            provider: self.sync_config.provider.clone(),
            server_url: self.sync_config.server_url.clone(),
            username: self.sync_config.username.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&persisted) {
            let _ = std::fs::write(path, json);
        }
    }

    fn clear_sync_config(&mut self) {
        self.sync_config.server_url.clear();
        self.sync_config.username.clear();
        self.sync_config.token_or_password.clear();
        let _ = std::fs::remove_file(Database::sync_config_path());
        self.status_message = "已清空保存的同步服务器与账号配置".into();
    }

    fn reload_all(&mut self) {
        self.calendars = self.db.list_calendars().unwrap_or_default();
        self.events = self.db.list_events().unwrap_or_default();
        self.todos = self.db.list_todos().unwrap_or_default();
    }

    fn default_calendar_id(&self) -> String {
        self.calendars
            .first()
            .map(|c| c.id.clone())
            .unwrap_or_default()
    }

    fn save_event_with_scope(&mut self, mut edited: Event, scope: i32, occurrence_date: NaiveDate) {
        if self.is_syncing() {
            self.status_message = "同步进行中，请稍后再修改日程".into();
            return;
        }
        let existing = self.events.iter().find(|e| e.id == edited.id).cloned();
        if let Some(mut base) = existing.filter(|e| e.recurrence != Recurrence::None) {
            let occurrence = base.occurrence_start_on(occurrence_date).unwrap_or(occurrence_date);
            match scope {
                1 => {
                    if !base.exception_dates.contains(&occurrence) {
                        base.exception_dates.push(occurrence);
                    }
                    let _ = self.db.upsert_event(&base);
                    edited.id = Uuid::new_v4().to_string();
                    edited.recurrence = Recurrence::None;
                    edited.exception_dates.clear();
                    edited.recurrence_until = None;
                    let _ = self.db.upsert_event(&edited);
                }
                2 => {
                    if let Some(previous) = occurrence.pred_opt() {
                        let _ = self.db.truncate_event_series(&base.id, previous);
                    } else {
                        let _ = self.db.delete_event(&base.id);
                    }
                    edited.id = Uuid::new_v4().to_string();
                    edited.exception_dates.retain(|d| *d >= occurrence);
                    let _ = self.db.upsert_event(&edited);
                }
                _ => { let _ = self.db.upsert_event(&edited); }
            }
        } else {
            let _ = self.db.upsert_event(&edited);
        }
        self.status_message = "日程已保存".into();
        self.reload_all();
    }

    fn delete_event_occurrence(&mut self, id: &str, occurrence_date: NaiveDate, mode: i32) {
        if self.is_syncing() {
            self.status_message = "同步进行中，请稍后再删除日程".into();
            return;
        }
        if let Some(mut ev) = self.events.iter().find(|e| e.id == id).cloned() {
            if ev.recurrence == Recurrence::None {
                let _ = self.db.delete_event(id);
            } else {
                let occurrence = ev.occurrence_start_on(occurrence_date).unwrap_or(occurrence_date);
                match mode {
                    0 => {
                        if !ev.exception_dates.contains(&occurrence) {
                            ev.exception_dates.push(occurrence);
                        }
                        let _ = self.db.upsert_event(&ev);
                    }
                    1 => {
                        if let Some(previous) = occurrence.pred_opt() {
                            let _ = self.db.truncate_event_series(id, previous);
                        } else {
                            let _ = self.db.delete_event(id);
                        }
                    }
                    _ => { let _ = self.db.delete_event(id); }
                }
            }
        }
        self.reload_all();
    }

    fn calendar_index(&self, cal_id: &str) -> i32 {
        self.calendars
            .iter()
            .position(|c| c.id == cal_id)
            .unwrap_or(0) as i32
    }

    fn calendar_id_from_index(&self, idx: i32) -> String {
        if idx >= 0 {
            self.calendars
                .get(idx as usize)
                .map(|c| c.id.clone())
                .unwrap_or_else(|| self.default_calendar_id())
        } else {
            self.default_calendar_id()
        }
    }

    fn calendar_color(&self, cal_id: &str) -> Color {
        self.calendars
            .iter()
            .find(|c| c.id == cal_id)
            .map(|c| parse_slint_color(&c.color))
            .unwrap_or_else(|| Color::from_rgb_u8(37, 99, 235))
    }

    fn is_calendar_visible(&self, cal_id: &str) -> bool {
        self.calendars
            .iter()
            .find(|c| c.id == cal_id)
            .map(|c| c.is_visible)
            .unwrap_or(true)
    }

    fn visible_events_on(&self, date: NaiveDate) -> Vec<Event> {
        let q = self.search_query.trim().to_lowercase();
        self.events
            .iter()
            .filter(|ev| self.is_calendar_visible(&ev.calendar_id))
            .filter(|ev| ev.occurs_on(date))
            .filter(|ev| {
                q.is_empty()
                    || ev.summary.to_lowercase().contains(&q)
                    || ev.description.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    fn filtered_sorted_todos(&self) -> Vec<Todo> {
        let q = self.search_query.trim().to_lowercase();
        let mut list: Vec<Todo> = self
            .todos
            .iter()
            .filter(|td| self.is_calendar_visible(&td.calendar_id))
            .filter(|td| self.show_completed_todos || !td.completed)
            .filter(|td| {
                q.is_empty()
                    || td.title.to_lowercase().contains(&q)
                    || td.description.to_lowercase().contains(&q)
            })
            .cloned()
            .collect();

        match self.todo_sort {
            TodoSortBy::Priority => list.sort_by_key(|t| (t.completed, t.priority, t.due_date)),
            TodoSortBy::DueDate => list.sort_by_key(|t| (t.completed, t.due_date, t.priority)),
            TodoSortBy::Calendar => list.sort_by(|a, b| {
                a.calendar_id
                    .cmp(&b.calendar_id)
                    .then(a.priority.cmp(&b.priority))
            }),
        }
        list
    }

    fn shift_selected_date(&mut self, dir: i64) {
        let days = match self.sub_view {
            CalendarSubView::Day => 1,
            CalendarSubView::Week => 7,
            CalendarSubView::Month => 30,
            CalendarSubView::Year => 365,
        };
        self.selected_date += Duration::days(dir * days);
    }

    fn is_importing(&self) -> bool {
        self.import_state
            .lock()
            .map(|s| s.active)
            .unwrap_or(false)
    }

    fn is_syncing(&self) -> bool {
        self.sync_state.lock().map(|s| s.active).unwrap_or(false)
    }
}

pub struct RustCalController {
    window: MainWindow,
    state: Arc<Mutex<AppState>>,
}

impl RustCalController {
    pub fn new() -> Result<Self, slint::PlatformError> {
        Self::new_with_startup_notes(Vec::new())
    }

    pub fn new_with_startup_notes(startup_notes: Vec<String>) -> Result<Self, slint::PlatformError> {
        let app_state = AppState::new(startup_notes).map_err(|err| {
            slint::PlatformError::Other(format!("无法初始化本地 SQLite 数据库: {err}"))
        })?;
        let state = Arc::new(Mutex::new(app_state));
        let window = MainWindow::new()?;

        #[cfg(has_donate_qr)]
        {
            let bytes: &'static [u8] =
                include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/donate_qr.png"));
            if let Ok(img) = slint::Image::load_from_data(bytes, None) {
                window.set_has_donate_qr(true);
                window.set_donate_qr_image(img);
            }
        }

        let ctrl = Self { window, state };
        ctrl.refresh_ui();
        ctrl.bind_callbacks();
        Ok(ctrl)
    }

    pub fn run(&mut self) -> Result<(), slint::PlatformError> {
        let weak = self.window.as_weak();
        let state = Arc::clone(&self.state);
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(180),
            move || {
                let mut changed = false;
                if let Ok(mut st) = state.lock() {
                    if let Some(msg) = st
                        .sync_state
                        .lock()
                        .ok()
                        .and_then(|mut s| s.finished_message.take())
                    {
                        st.status_message = msg;
                        st.reload_all();
                        changed = true;
                    }
                    if let Some(msg) = st
                        .import_state
                        .lock()
                        .ok()
                        .and_then(|mut s| s.finished_message.take())
                    {
                        st.status_message = msg;
                        st.reload_all();
                        changed = true;
                    }
                    if st.is_importing() || st.is_syncing() {
                        changed = true;
                    }
                }
                if changed {
                    if let Some(win) = weak.upgrade() {
                        Self::sync_window_from_state(&win, &state);
                    }
                }
            },
        );

        self.window.run()
    }

    fn refresh_ui(&self) {
        Self::sync_window_from_state(&self.window, &self.state);
    }

    fn sync_window_from_state(window: &MainWindow, state_arc: &Arc<Mutex<AppState>>) {
        #[cfg(target_os = "android")]
        window.set_is_mobile(true);
        #[cfg(not(target_os = "android"))]
        window.set_is_mobile(false);

        let st = match state_arc.lock() {
            Ok(g) => g,
            Err(_) => return,
        };

        window.set_theme_fg(parse_slint_color(&st.theme.fg_color));
        window.set_theme_bg(parse_slint_color(&st.theme.bg_color));
        window.set_month_date_fg(parse_slint_color(&st.theme.month_date_fg_color));
        window.set_month_cell_transparent(st.theme.month_cell_transparent);
        window.set_month_cell_bg(parse_slint_color(&st.theme.month_cell_bg_color));

        window.set_active_tab(match st.active_tab {
            MainTab::Calendar => 0,
            MainTab::Todos => 1,
            MainTab::SyncAndBackup => 2,
        });
        window.set_sub_view(match st.sub_view {
            CalendarSubView::Month => 0,
            CalendarSubView::Week => 1,
            CalendarSubView::Day => 2,
            CalendarSubView::Year => 3,
        });

        let sel = st.selected_date;
        window.set_selected_date_title(
            format!(
                "{}年{:02}月{:02}日 {}",
                sel.year(),
                sel.month(),
                sel.day(),
                weekday_cn(sel.weekday())
            )
            .into(),
        );
        window.set_selected_date_iso(sel.format("%Y-%m-%d").to_string().into());
        window.set_selected_year(sel.year());
        window.set_selected_month(sel.month() as i32);
        window.set_selected_month_title(format!("{}年{:02}月日程", sel.year(), sel.month()).into());
        window.set_search_query(st.search_query.clone().into());
        window.set_status_message(st.status_message.clone().into());
        window.set_bottom_stats(
            format!("日程: {} | 任务: {}", st.events.len(), st.todos.len()).into(),
        );

        let can_del = st.calendars.len() > 1;
        let cal_items: Vec<CalendarItem> = st
            .calendars
            .iter()
            .map(|c| CalendarItem {
                id: c.id.clone().into(),
                name: c.name.clone().into(),
                color: parse_slint_color(&c.color),
                is_visible: c.is_visible,
                can_delete: can_del,
            })
            .collect();
        window.set_calendars(ModelRc::new(VecModel::from(cal_items)));

        let cal_names: Vec<SharedString> = st
            .calendars
            .iter()
            .map(|c| SharedString::from(c.name.as_str()))
            .collect();
        window.set_calendar_names(ModelRc::new(VecModel::from(cal_names)));

        let today = Local::now().date_naive();
        let all_sorted_todos = st.filtered_sorted_todos();
        let top_todos: Vec<TodoSummaryItem> = all_sorted_todos
            .iter()
            .filter(|t| !t.completed)
            .take(5)
            .map(|td| todo_to_slint(td, st.calendar_color(&td.calendar_id), today))
            .collect();
        window.set_top_todos(ModelRc::new(VecModel::from(top_todos)));

        let todo_items: Vec<TodoSummaryItem> = all_sorted_todos
            .iter()
            .map(|td| todo_to_slint(td, st.calendar_color(&td.calendar_id), today))
            .collect();
        window.set_todo_list(ModelRc::new(VecModel::from(todo_items)));
        window.set_todo_sort(match st.todo_sort {
            TodoSortBy::Priority => 0,
            TodoSortBy::DueDate => 1,
            TodoSortBy::Calendar => 2,
        });
        window.set_show_completed_todos(st.show_completed_todos);

        // 月视图格子
        let first_day = NaiveDate::from_ymd_opt(sel.year(), sel.month(), 1).unwrap();
        let start_offset = first_day.weekday().num_days_from_monday() as i64;
        let grid_start = first_day - Duration::days(start_offset);
        let mut cells = Vec::with_capacity(42);
        for idx in 0..42 {
            let d = grid_start + Duration::days(idx as i64);
            let evs = st.visible_events_on(d);
            let colors: Vec<Color> = evs
                .iter()
                .take(4)
                .map(|e| parse_slint_color(e.urgency.bar_hex()))
                .collect();
            let bar_count = colors.len() as i32;
            cells.push(MonthCellData {
                day_text: format!("{}", d.day()).into(),
                date_iso: d.format("%Y-%m-%d").to_string().into(),
                is_current_month: d.month() == sel.month(),
                is_selected: d == sel,
                is_today: d == today,
                has_events: !evs.is_empty(),
                bar_count,
                bar0: colors.first().copied().unwrap_or_else(Color::default),
                bar1: colors.get(1).copied().unwrap_or_else(Color::default),
                bar2: colors.get(2).copied().unwrap_or_else(Color::default),
                bar3: colors.get(3).copied().unwrap_or_else(Color::default),
            });
        }
        window.set_month_cells(ModelRc::new(VecModel::from(cells)));

        // 周视图
        let monday = sel - Duration::days(sel.weekday().num_days_from_monday() as i64);
        let mut week_secs = Vec::with_capacity(7);
        for i in 0..7 {
            let d = monday + Duration::days(i);
            let evs = st.visible_events_on(d);
            let items_text = if evs.is_empty() {
                "  无日程".to_string()
            } else {
                evs.iter()
                    .map(|ev| {
                        let t = if ev.is_all_day {
                            "[全天]".to_string()
                        } else {
                            if ev.start_time.date() == ev.end_time.date() {
                                format!("{}-{}", ev.start_time.format("%H:%M"), ev.end_time.format("%H:%M"))
                            } else {
                                format!("{}-{}", ev.start_time.format("%m-%d %H:%M"), ev.end_time.format("%m-%d %H:%M"))
                            }
                        };
                        format!("  ■ {} {}", t, ev.summary)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            week_secs.push(WeekDaySection {
                header: format!("{} ({})", d.format("%m-%d"), weekday_cn(d.weekday())).into(),
                date_iso: d.format("%Y-%m-%d").to_string().into(),
                is_selected: d == sel,
                items_text: items_text.into(),
                has_events: !evs.is_empty(),
            });
        }
        window.set_week_sections(ModelRc::new(VecModel::from(week_secs)));

        // 日视图
        let day_evs = st.visible_events_on(sel);
        let all_day_lines: Vec<String> = day_evs
            .iter()
            .filter(|e| e.is_all_day)
            .map(|e| format!("■ {}", e.summary))
            .collect();
        window.set_day_all_day_text(all_day_lines.join("\n").into());

        let mut hours = Vec::with_capacity(24);
        for h in 0..24u32 {
            let matched: Vec<String> = day_evs
                .iter()
                .filter(|e| !e.is_all_day && e.start_time.hour() == h)
                .map(|e| {
                    format!(
                        "[{}-{}] {}",
                        e.start_time.format("%H:%M"),
                        e.end_time.format("%H:%M"),
                        e.summary
                    )
                })
                .collect();
            let has = !matched.is_empty();
            hours.push(DayHourRow {
                hour_label: format!("{:02}:00", h).into(),
                events_text: matched.join("  |  ").into(),
                has_events: has,
            });
        }
        window.set_day_hours(ModelRc::new(VecModel::from(hours)));

        // 年视图卡片与明细
        let yr = sel.year();
        let mut ycards = Vec::with_capacity(12);
        let mut ygroups = Vec::with_capacity(12);
        for m in 1..=12u32 {
            let days = days_in_month(yr, m);
            let mut entries: Vec<(NaiveDate, Event)> = Vec::new();
            for d in 1..=days {
                if let Some(date) = NaiveDate::from_ymd_opt(yr, m, d) {
                    for ev in st.visible_events_on(date) {
                        entries.push((date, ev));
                    }
                }
            }
            let cnt = entries.len();
            ycards.push(YearMonthCard {
                month_num: m as i32,
                title: format!("{} 月", m).into(),
                count_text: if cnt > 0 {
                    format!("共 {} 项日程", cnt)
                } else {
                    "暂无日程".to_string()
                }
                .into(),
                has_events: cnt > 0,
                is_selected: sel.month() == m,
            });

            let detail_items: Vec<YearDetailItem> = entries
                .into_iter()
                .map(|(date, ev)| YearDetailItem {
                    event_id: ev.id.into(),
                    date_iso: date.format("%Y-%m-%d").to_string().into(),
                    date_label: format!(
                        "{:02}-{:02} ({})",
                        date.month(),
                        date.day(),
                        weekday_cn(date.weekday())
                    )
                    .into(),
                    time_label: if ev.is_all_day {
                        "[全天]".to_string()
                    } else {
                        format!(
                            "{}-{}",
                            ev.start_time.format("%H:%M"),
                            ev.end_time.format("%H:%M")
                        )
                    }
                    .into(),
                    summary: ev.summary.into(),
                    urgency_color: parse_slint_color(ev.urgency.bar_hex()),
                })
                .collect();

            ygroups.push(YearMonthGroup {
                header: format!("{} 年 {:02} 月", yr, m).into(),
                count_label: format!("({} 项)", cnt).into(),
                has_events: cnt > 0,
                items: ModelRc::new(VecModel::from(detail_items)),
            });
        }
        window.set_year_cards(ModelRc::new(VecModel::from(ycards)));
        window.set_year_groups(ModelRc::new(VecModel::from(ygroups)));

        // 当日详情与冲突
        let mut conflicts = Vec::new();
        for i in 0..day_evs.len() {
            for j in (i + 1)..day_evs.len() {
                if day_evs[i].conflicts_with(&day_evs[j], sel) {
                    conflicts.push(SharedString::from(format!(
                        "  • 「{}」 与 「{}」 时间重叠",
                        day_evs[i].summary, day_evs[j].summary
                    )));
                }
            }
        }
        window.set_conflict_lines(ModelRc::new(VecModel::from(conflicts)));

        let insp_items: Vec<InspectorEventItem> = day_evs
            .iter()
            .map(|ev| {
                let desc = if ev.description.contains("月视图中将以")
                    && ev.description.contains("横条展示")
                {
                    String::new()
                } else {
                    ev.description.clone()
                };
                InspectorEventItem {
                    id: ev.id.clone().into(),
                    summary: ev.summary.clone().into(),
                    urgency_label: ev.urgency.label().into(),
                    urgency_color: parse_slint_color(ev.urgency.bar_hex()),
                    recurrence_label: ev.recurrence.label().into(),
                    has_recurrence: ev.recurrence != Recurrence::None,
                    time_desc: if ev.is_all_day {
                        "全天事件".to_string()
                    } else {
                        if ev.start_time.date() == ev.end_time.date() {
                            format!("{} ~ {}", ev.start_time.format("%H:%M"), ev.end_time.format("%H:%M"))
                        } else {
                            format!("{} ~ {}", ev.start_time.format("%m-%d %H:%M"), ev.end_time.format("%m-%d %H:%M"))
                        }
                    }
                    .into(),
                    reminder_desc: ev
                        .reminder_minutes
                        .map(|m| format!("提前 {} 分钟提醒", m))
                        .unwrap_or_default()
                        .into(),
                    has_reminder: ev.reminder_minutes.is_some(),
                    description: desc.into(),
                }
            })
            .collect();
        window.set_day_events(ModelRc::new(VecModel::from(insp_items)));

        // 同步与设置字段
        window.set_db_path_text(Database::default_db_path().display().to_string().into());
        window.set_import_dir_text(crate::platform::import_dir().display().to_string().into());
        window.set_export_dir_text(crate::platform::export_dir().display().to_string().into());
        window.set_sync_provider_idx(if st.sync_config.provider.eq_ignore_ascii_case("WebDAV") {
            1
        } else {
            0
        });
        window.set_sync_server_url(st.sync_config.server_url.clone().into());
        window.set_sync_username(st.sync_config.username.clone().into());
        window.set_sync_mode_idx(match st.sync_mode {
            SyncMode::Merge => 0,
            SyncMode::LocalToCloud => 1,
            SyncMode::CloudToLocal => 2,
        });

        let syncing = st.is_syncing();
        window.set_is_syncing(syncing);
        if let Ok(s) = st.sync_state.lock() {
            window.set_sync_stage(if s.stage.is_empty() {
                "后台任务正在运行…".into()
            } else {
                s.stage.clone().into()
            });
        }

        if let Ok(imp) = st.import_state.lock() {
            window.set_show_import_modal(imp.active);
            window.set_import_stage(imp.stage.clone().into());
            let ratio = if imp.total > 0 {
                (imp.current as f32 / imp.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            window.set_import_ratio(ratio);
            window.set_import_detail(
                format!("进度: {} / {} （后台异步执行中）", imp.current, imp.total).into(),
            );
        };
    }

    fn bind_callbacks(&self) {
        let win = self.window.as_weak();
        let state = Arc::clone(&self.state);

        // 导航与视图
        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_tab_changed(move |idx| {
                if let Ok(mut st) = state.lock() {
                    st.active_tab = match idx {
                        1 => MainTab::Todos,
                        2 => MainTab::SyncAndBackup,
                        _ => MainTab::Calendar,
                    };
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_sub_view_changed(move |idx| {
                if let Ok(mut st) = state.lock() {
                    st.sub_view = match idx {
                        1 => CalendarSubView::Week,
                        2 => CalendarSubView::Day,
                        3 => CalendarSubView::Year,
                        _ => CalendarSubView::Month,
                    };
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_shift_date(move |dir| {
                if let Ok(mut st) = state.lock() {
                    st.shift_selected_date(dir as i64);
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_jump_today(move || {
                if let Ok(mut st) = state.lock() {
                    st.selected_date = Local::now().date_naive();
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_select_date_iso(move |iso| {
                if let Ok(d) = NaiveDate::parse_from_str(iso.trim(), "%Y-%m-%d") {
                    if let Ok(mut st) = state.lock() {
                        st.selected_date = d;
                    }
                    if let Some(w) = win.upgrade() {
                        Self::sync_window_from_state(&w, &state);
                    }
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_jump_to_month(move |m| {
                if let Ok(mut st) = state.lock() {
                    let yr = st.selected_date.year();
                    if let Some(d) = NaiveDate::from_ymd_opt(yr, (m as u32).clamp(1, 12), 1) {
                        // 年视图中选择月份只切换该月详情，不离开年视图。
                        st.selected_date = d;
                    }
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_jump_to_day_view(move |iso| {
                if let Ok(d) = NaiveDate::parse_from_str(iso.trim(), "%Y-%m-%d") {
                    if let Ok(mut st) = state.lock() {
                        st.selected_date = d;
                        st.sub_view = CalendarSubView::Day;
                    }
                    if let Some(w) = win.upgrade() {
                        Self::sync_window_from_state(&w, &state);
                    }
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_search_changed(move |q| {
                if let Ok(mut st) = state.lock() {
                    st.search_query = q.into();
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        // 日历管理
        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_toggle_calendar_visible(move |id, vis| {
                if let Ok(mut st) = state.lock() {
                    if st.is_syncing() {
                        st.status_message = "同步进行中，请稍后再修改日历".into();
                    } else if let Some(mut cal) = st.calendars.iter().find(|c| c.id == id.as_str()).cloned() {
                        cal.is_visible = vis;
                        let _ = st.db.upsert_calendar(&cal);
                        st.reload_all();
                    }
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_delete_calendar(move |id| {
                if let Ok(mut st) = state.lock() {
                    let _ = st.db.delete_calendar(id.as_str());
                    st.reload_all();
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            self.window.on_open_new_calendar_modal(move || {
                if let Some(w) = win.upgrade() {
                    w.set_cal_new_name("".into());
                    w.set_cal_new_color("#8B5CF6".into());
                    w.set_cal_new_acc_idx(0);
                    w.set_cal_new_sync_url("".into());
                    w.set_show_cal_modal(true);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_save_new_calendar(move || {
                if let Some(w) = win.upgrade() {
                    let name = w.get_cal_new_name().trim().to_string();
                    let color = w.get_cal_new_color().trim().to_string();
                    let acc = match w.get_cal_new_acc_idx() {
                        1 => "caldav",
                        2 => "google",
                        3 => "outlook",
                        _ => "local",
                    };
                    let url_raw = w.get_cal_new_sync_url().trim().to_string();
                    if let Ok(mut st) = state.lock() {
                        if st.is_syncing() {
                            st.status_message = "同步进行中，请稍后再修改日历".into();
                        } else {
                            let _ = st.db.upsert_calendar(&Calendar {
                                id: Uuid::new_v4().to_string(),
                                name: if name.is_empty() {
                                    "新日历".into()
                                } else {
                                    name
                                },
                                color: if color.is_empty() {
                                    "#8B5CF6".into()
                                } else {
                                    color
                                },
                                account_type: acc.into(),
                                is_visible: true,
                                sync_url: if url_raw.is_empty() { None } else { Some(url_raw) },
                            });
                            st.reload_all();
                        }
                    }
                    w.set_show_cal_modal(false);
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        // 日程增删改
        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_open_new_event_modal(move || {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        st.editing_event_id = None;
                        w.set_event_is_edit(false);
                        w.set_ev_cal_idx(0);
                        w.set_ev_urgency_idx(2);
                        w.set_ev_summary("".into());
                        let date_text = st.selected_date.format("%Y-%m-%d").to_string();
                        w.set_ev_date(date_text.clone().into());
                        w.set_ev_start_date(date_text.clone().into());
                        w.set_ev_end_date(date_text.into());
                        w.set_ev_recurrence_until("".into());
                        w.set_ev_end_date_focus_token(0);
                        w.set_ev_end_time_focus_token(0);
                        w.set_ev_recurrence_until_focus_token(0);
                        w.set_ev_all_day(false);
                        w.set_ev_start_time("09:00".into());
                        w.set_ev_end_time("10:00".into());
                        w.set_ev_recurrence_idx(0);
                        w.set_ev_edit_scope_idx(0);
                        w.set_ev_reminder("15".into());
                        w.set_ev_description("".into());
                    }
                    w.set_show_event_modal(true);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_open_edit_event_modal(move |id| {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        if let Some(ev) = st.events.iter().find(|e| e.id == id.as_str()).cloned() {
                            st.editing_event_id = Some(ev.id.clone());
                            w.set_event_is_edit(true);
                            w.set_ev_cal_idx(st.calendar_index(&ev.calendar_id));
                            w.set_ev_urgency_idx(match ev.urgency {
                                EventUrgency::ImportantUrgent => 0,
                                EventUrgency::ImportantNotUrgent => 1,
                                EventUrgency::NormalNotUrgent => 2,
                                EventUrgency::NormalUrgent => 3,
                                EventUrgency::ReminderOnly => 4,
                            });
                            w.set_ev_summary(ev.summary.into());
                            w.set_ev_date(ev.start_time.date().format("%Y-%m-%d").to_string().into());
                            w.set_ev_start_date(ev.start_time.date().format("%Y-%m-%d").to_string().into());
                            w.set_ev_end_date(ev.end_time.date().format("%Y-%m-%d").to_string().into());
                            w.set_ev_recurrence_until(ev.recurrence_until
                                .map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default().into());
                            w.set_ev_end_date_focus_token(0);
                            w.set_ev_end_time_focus_token(0);
                            w.set_ev_recurrence_until_focus_token(0);
                            w.set_ev_all_day(ev.is_all_day);
                            w.set_ev_start_time(ev.start_time.format("%H:%M").to_string().into());
                            w.set_ev_end_time(ev.end_time.format("%H:%M").to_string().into());
                            w.set_ev_recurrence_idx(match ev.recurrence {
                                Recurrence::None => 0,
                                Recurrence::Daily => 1,
                                Recurrence::Weekly => 2,
                                Recurrence::Monthly => 3,
                                Recurrence::Yearly => 4,
                            });
                            w.set_ev_edit_scope_idx(0);
                            w.set_ev_reminder(
                                ev.reminder_minutes
                                    .map(|m| m.to_string())
                                    .unwrap_or_default()
                                    .into(),
                            );
                            w.set_ev_description(ev.description.into());
                            w.set_show_event_modal(true);
                        }
                    }
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_save_event_modal(move || {
                if let Some(w) = win.upgrade() {
                    let cal_idx = w.get_ev_cal_idx();
                    let urg_idx = w.get_ev_urgency_idx();
                    let summary = w.get_ev_summary().trim().to_string();
                    let start_date_str = w.get_ev_start_date().trim().to_string();
                    let end_date_str = w.get_ev_end_date().trim().to_string();
                    let recurrence_until_str = w.get_ev_recurrence_until().trim().to_string();
                    let all_day = w.get_ev_all_day();
                    let start_str = w.get_ev_start_time().trim().to_string();
                    let end_str = w.get_ev_end_time().trim().to_string();
                    let rec_idx = w.get_ev_recurrence_idx();
                    let rem_str = w.get_ev_reminder().trim().to_string();
                    let desc = w.get_ev_description().to_string();

                    if let Ok(mut st) = state.lock() {
                        if st.is_syncing() {
                            st.status_message = "同步进行中，请稍后再修改日程".into();
                        } else {
                            let start_date = match NaiveDate::parse_from_str(&start_date_str, "%Y-%m-%d") {
                                Ok(value) => value,
                                Err(_) => {
                                    st.status_message = "开始日期格式错误，请使用 YYYY-MM-DD".into();
                                    if let Some(w) = win.upgrade() { Self::sync_window_from_state(&w, &state); }
                                    return;
                                }
                            };
                            let end_date = match NaiveDate::parse_from_str(&end_date_str, "%Y-%m-%d") {
                                Ok(value) => value,
                                Err(_) => {
                                    st.status_message = "结束日期格式错误，请使用 YYYY-MM-DD（已定位到结束日期）".into();
                                    if let Some(w) = win.upgrade() {
                                        w.set_ev_end_date_focus_token(w.get_ev_end_date_focus_token() + 1);
                                        Self::sync_window_from_state(&w, &state);
                                    }
                                    return;
                                }
                            };
                            if end_date < start_date {
                                st.status_message = "结束日期不能早于开始日期（已定位到结束日期）".into();
                                if let Some(w) = win.upgrade() {
                                    w.set_ev_end_date_focus_token(w.get_ev_end_date_focus_token() + 1);
                                    Self::sync_window_from_state(&w, &state);
                                }
                                return;
                            }
                            let start_t = match NaiveTime::parse_from_str(&start_str, "%H:%M") {
                                Ok(value) => value,
                                Err(_) => {
                                    st.status_message = "开始时间格式错误，请使用 HH:MM".into();
                                    if let Some(w) = win.upgrade() { Self::sync_window_from_state(&w, &state); }
                                    return;
                                }
                            };
                            let end_t = match NaiveTime::parse_from_str(&end_str, "%H:%M") {
                                Ok(value) => value,
                                Err(_) => {
                                    st.status_message = "结束时间格式错误，请使用 HH:MM".into();
                                    if let Some(w) = win.upgrade() { Self::sync_window_from_state(&w, &state); }
                                    return;
                                }
                            };
                            if !is_valid_event_time_range(
                                start_date.and_time(start_t),
                                end_date.and_time(end_t),
                                all_day,
                            ) {
                                st.status_message = "结束日期和时间必须晚于开始日期和时间".into();
                                if let Some(w) = win.upgrade() {
                                    w.set_ev_end_time_focus_token(w.get_ev_end_time_focus_token() + 1);
                                    Self::sync_window_from_state(&w, &state);
                                }
                                return;
                            }
                            let recurrence_until = if rec_idx > 0 && !recurrence_until_str.is_empty() {
                                match NaiveDate::parse_from_str(&recurrence_until_str, "%Y-%m-%d") {
                                    Ok(value) if value >= start_date => Some(value),
                                    Ok(_) => {
                                        st.status_message = "重复截止日期不能早于开始日期".into();
                                        if let Some(w) = win.upgrade() {
                                            w.set_ev_recurrence_until_focus_token(w.get_ev_recurrence_until_focus_token() + 1);
                                            Self::sync_window_from_state(&w, &state);
                                        }
                                        return;
                                    }
                                    Err(_) => {
                                        st.status_message = "重复截止日期格式错误，请使用 YYYY-MM-DD".into();
                                        if let Some(w) = win.upgrade() {
                                            w.set_ev_recurrence_until_focus_token(w.get_ev_recurrence_until_focus_token() + 1);
                                            Self::sync_window_from_state(&w, &state);
                                        }
                                        return;
                                    }
                                }
                            } else { None };

                            let existing_event = st.editing_event_id.as_ref()
                                .and_then(|eid| st.events.iter().find(|e| &e.id == eid)).cloned();
                            let existing_exc = existing_event.as_ref()
                                .map(|e| e.exception_dates.clone()).unwrap_or_default();

                            let ev = Event {
                                id: st
                                    .editing_event_id
                                    .take()
                                    .unwrap_or_else(|| Uuid::new_v4().to_string()),
                                calendar_id: st.calendar_id_from_index(cal_idx),
                                summary: if summary.is_empty() {
                                    "未命名日程".into()
                                } else {
                                    summary
                                },
                                description: desc,
                                start_time: start_date.and_time(start_t),
                                end_time: end_date.and_time(end_t),
                                is_all_day: all_day,
                                recurrence: match rec_idx {
                                    1 => Recurrence::Daily,
                                    2 => Recurrence::Weekly,
                                    3 => Recurrence::Monthly,
                                    4 => Recurrence::Yearly,
                                    _ => Recurrence::None,
                                },
                                exception_dates: existing_exc,
                                recurrence_until: recurrence_until,
                                reminder_minutes: rem_str.parse::<i64>().ok(),
                                urgency: match urg_idx {
                                    0 => EventUrgency::ImportantUrgent,
                                    1 => EventUrgency::ImportantNotUrgent,
                                    3 => EventUrgency::NormalUrgent,
                                    4 => EventUrgency::ReminderOnly,
                                    _ => EventUrgency::NormalNotUrgent,
                                },
                            };
                            let scope = w.get_ev_edit_scope_idx();
                            let occurrence = st.selected_date;
                            st.save_event_with_scope(ev, scope, occurrence);
                        }
                    }
                    w.set_show_event_modal(false);
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_delete_event(move |id| {
                if let Ok(mut st) = state.lock() {
                    if st.is_syncing() {
                        st.status_message = "同步进行中，请稍后再删除日程".into();
                    } else {
                        let _ = st.db.delete_event(id.as_str());
                        st.reload_all();
                    }
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_delete_event_occurrence(move |id, mode| {
                if let Ok(mut st) = state.lock() {
                    let selected = st.selected_date;
                    st.delete_event_occurrence(id.as_str(), selected, mode);
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_skip_event_once(move |id| {
                if let Ok(mut st) = state.lock() {
                    if st.is_syncing() {
                        st.status_message = "同步进行中，请稍后再修改日程".into();
                    } else {
                        let sel = st.selected_date;
                        if let Some(mut ev) = st.events.iter().find(|e| e.id == id.as_str()).cloned() {
                            let occurrence = ev.occurrence_start_on(sel).unwrap_or(sel);
                            if !ev.exception_dates.contains(&occurrence) {
                                ev.exception_dates.push(occurrence);
                                let _ = st.db.upsert_event(&ev);
                                st.reload_all();
                            }
                        }
                    }
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        // 任务增删改
        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_open_new_todo_modal(move || {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        st.editing_todo_id = None;
                    }
                    w.set_todo_is_edit(false);
                    w.set_td_cal_idx(0);
                    w.set_td_title("".into());
                    w.set_td_priority(3);
                    w.set_td_due_date("".into());
                    w.set_td_completed(false);
                    w.set_td_description("".into());
                    w.set_show_todo_modal(true);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_open_edit_todo_modal(move |id| {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        if let Some(td) = st.todos.iter().find(|t| t.id == id.as_str()).cloned() {
                            st.editing_todo_id = Some(td.id.clone());
                            w.set_todo_is_edit(true);
                            w.set_td_cal_idx(st.calendar_index(&td.calendar_id));
                            w.set_td_title(td.title.into());
                            w.set_td_priority(td.priority as i32);
                            w.set_td_due_date(
                                td.due_date
                                    .map(|d| d.format("%Y-%m-%d").to_string())
                                    .unwrap_or_default()
                                    .into(),
                            );
                            w.set_td_completed(td.completed);
                            w.set_td_description(td.description.into());
                            w.set_show_todo_modal(true);
                        }
                    }
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_save_todo_modal(move || {
                if let Some(w) = win.upgrade() {
                    let cal_idx = w.get_td_cal_idx();
                    let title = w.get_td_title().trim().to_string();
                    let prio = w.get_td_priority().clamp(1, 9) as u8;
                    let due_str = w.get_td_due_date().trim().to_string();
                    let completed = w.get_td_completed();
                    let desc = w.get_td_description().to_string();

                    if let Ok(mut st) = state.lock() {
                        if st.is_syncing() {
                            st.status_message = "同步进行中，请稍后再修改任务".into();
                        } else {
                            let due = NaiveDate::parse_from_str(&due_str, "%Y-%m-%d").ok();
                            let td = Todo {
                                id: st
                                    .editing_todo_id
                                    .take()
                                    .unwrap_or_else(|| Uuid::new_v4().to_string()),
                                calendar_id: st.calendar_id_from_index(cal_idx),
                                title: if title.is_empty() {
                                    "未命名任务".into()
                                } else {
                                    title
                                },
                                description: desc,
                                priority: prio,
                                completed,
                                due_date: due,
                            };
                            let _ = st.db.upsert_todo(&td);
                            st.reload_all();
                        }
                    }
                    w.set_show_todo_modal(false);
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_toggle_todo_completed(move |id, done| {
                if let Ok(mut st) = state.lock() {
                    if st.is_syncing() {
                        st.status_message = "同步进行中，请稍后再修改任务".into();
                    } else if let Some(mut td) = st.todos.iter().find(|t| t.id == id.as_str()).cloned() {
                        td.completed = done;
                        let _ = st.db.upsert_todo(&td);
                        st.reload_all();
                    }
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_delete_todo(move |id| {
                if let Ok(mut st) = state.lock() {
                    if st.is_syncing() {
                        st.status_message = "同步进行中，请稍后再删除任务".into();
                    } else {
                        let _ = st.db.delete_todo(id.as_str());
                        st.reload_all();
                    }
                }
                if let Some(w) = win.upgrade() {
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_todo_filter_changed(move || {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        st.todo_sort = match w.get_todo_sort() {
                            1 => TodoSortBy::DueDate,
                            2 => TodoSortBy::Calendar,
                            _ => TodoSortBy::Priority,
                        };
                        st.show_completed_todos = w.get_show_completed_todos();
                    }
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        // 导入导出与同步
        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_export_ics(move || {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        let content = ical::export_to_ics(&st.events, &st.todos);
                        #[cfg(not(target_os = "android"))]
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name("rustcal_export.ics")
                                .save_file()
                            {
                                st.status_message = match std::fs::write(&path, content.as_bytes()) {
                                    Ok(()) => format!("已成功导出 UTF-8 ICS 至 {}", path.display()),
                                    Err(e) => format!("导出失败: {e}"),
                                };
                            }
                        }
                        #[cfg(target_os = "android")]
                        {
                            let export_ics = crate::platform::export_dir().join("rustcal_export.ics");
                            st.status_message = match std::fs::write(&export_ics, content.as_bytes()) {
                                Ok(()) => format!("ICS 已导出：{}", export_ics.display()),
                                Err(e) => format!("ICS 导出失败：{e}"),
                            };
                        }
                    }
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_import_ics(move || {
                if let Some(w) = win.upgrade() {
                    #[cfg(not(target_os = "android"))]
                    let chosen = rfd::FileDialog::new()
                        .add_filter("iCalendar", &["ics"])
                        .pick_file();
                    #[cfg(target_os = "android")]
                    let chosen = {
                        let p = crate::platform::import_dir().join("rustcal_import.ics");
                        if p.exists() {
                            Some(p)
                        } else {
                            if let Ok(mut st) = state.lock() {
                                st.status_message = format!("请先将 ICS 文件放入：{}", p.display());
                            }
                            None
                        }
                    };

                    if let Some(path) = chosen {
                        Self::spawn_ics_import(&state, path);
                    }
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_export_json(move || {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        match ical::export_to_json(&st.calendars, &st.events, &st.todos) {
                            Ok(json) => {
                                #[cfg(not(target_os = "android"))]
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name("rustcal_backup.json")
                                    .save_file()
                                {
                                    st.status_message = match std::fs::write(&path, json) {
                                        Ok(()) => format!("JSON 完整备份已保存至 {}", path.display()),
                                        Err(e) => format!("保存失败: {e}"),
                                    };
                                }
                                #[cfg(target_os = "android")]
                                {
                                    let export_json =
                                        crate::platform::export_dir().join("rustcal_backup.json");
                                    st.status_message = match std::fs::write(&export_json, json) {
                                        Ok(()) => format!("JSON 备份已导出：{}", export_json.display()),
                                        Err(e) => format!("JSON 备份保存失败：{e}"),
                                    };
                                }
                            }
                            Err(e) => st.status_message = format!("序列化失败: {e}"),
                        }
                    }
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_import_json(move || {
                if let Some(w) = win.upgrade() {
                    #[cfg(not(target_os = "android"))]
                    let chosen = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .pick_file();
                    #[cfg(target_os = "android")]
                    let chosen = {
                        let p = crate::platform::import_dir().join("rustcal_backup.json");
                        if p.exists() {
                            Some(p)
                        } else {
                            if let Ok(mut st) = state.lock() {
                                st.status_message = format!("请先将 JSON 备份放入：{}", p.display());
                            }
                            None
                        }
                    };

                    if let Some(path) = chosen {
                        Self::spawn_json_import(&state, path);
                    }
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_save_sync_fields(move || {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        st.sync_config.provider = if w.get_sync_provider_idx() == 1 {
                            "WebDAV".into()
                        } else {
                            "CalDAV".into()
                        };
                        st.sync_config.server_url = w.get_sync_server_url().trim().to_string();
                        st.sync_config.username = w.get_sync_username().trim().to_string();
                        st.save_sync_config();
                    }
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_test_sync_connection(move || {
                if let Some(w) = win.upgrade() {
                    Self::apply_sync_inputs_to_state(&w, &state);
                    Self::spawn_connection_test(&state);
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_start_sync_now(move || {
                if let Some(w) = win.upgrade() {
                    Self::apply_sync_inputs_to_state(&w, &state);
                    Self::spawn_caldav_sync(&state);
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }

        {
            let win = win.clone();
            let state = Arc::clone(&state);
            self.window.on_clear_sync_config(move || {
                if let Some(w) = win.upgrade() {
                    if let Ok(mut st) = state.lock() {
                        st.clear_sync_config();
                    }
                    w.set_sync_password("".into());
                    Self::sync_window_from_state(&w, &state);
                }
            });
        }
    }

    fn apply_sync_inputs_to_state(window: &MainWindow, state_arc: &Arc<Mutex<AppState>>) {
        if let Ok(mut st) = state_arc.lock() {
            st.sync_config.provider = if window.get_sync_provider_idx() == 1 {
                "WebDAV".into()
            } else {
                "CalDAV".into()
            };
            st.sync_config.server_url = window.get_sync_server_url().trim().to_string();
            st.sync_config.username = window.get_sync_username().trim().to_string();
            st.sync_config.token_or_password = window.get_sync_password().to_string();
            st.sync_mode = match window.get_sync_mode_idx() {
                1 => SyncMode::LocalToCloud,
                2 => SyncMode::CloudToLocal,
                _ => SyncMode::Merge,
            };
            st.save_sync_config();
        }
    }

    fn spawn_connection_test(state_arc: &Arc<Mutex<AppState>>) {
        let (cfg, sync_state, busy) = match state_arc.lock() {
            Ok(mut st) => {
                let busy = st.is_syncing() || st.is_importing();
                if !busy {
                    st.status_message = "CalDAV：正在后台测试连接…".into();
                    if let Ok(mut s) = st.sync_state.lock() {
                        s.active = true;
                        s.stage = "正在后台测试 CalDAV 连接…".into();
                        s.finished_message = None;
                    }
                }
                (st.sync_config.clone(), Arc::clone(&st.sync_state), busy)
            }
            Err(_) => return,
        };
        if busy {
            return;
        }
        std::thread::spawn(move || {
            let res = SyncEngine::test_connection(&cfg);
            if let Ok(mut s) = sync_state.lock() {
                s.active = false;
                s.stage.clear();
                s.finished_message = Some(match res {
                    Ok(msg) => format!("连接成功：{msg}"),
                    Err(e) => format!("连接失败：{e}"),
                });
            }
        });
    }

    fn spawn_caldav_sync(state_arc: &Arc<Mutex<AppState>>) {
        let payload = match state_arc.lock() {
            Ok(mut st) => {
                let busy = st.is_syncing() || st.is_importing();
                if busy {
                    None
                } else {
                    let label = st.sync_mode.label();
                    st.status_message = format!("CalDAV：正在执行{label}…");
                    if let Ok(mut s) = st.sync_state.lock() {
                        s.active = true;
                        s.stage = format!("正在执行{label}，网络请求在后台运行…");
                        s.finished_message = None;
                    }
                    Some((
                        st.sync_config.clone(),
                        st.sync_mode,
                        st.calendars.clone(),
                        st.events.clone(),
                        st.todos.clone(),
                        Arc::clone(&st.sync_state),
                    ))
                }
            }
            Err(_) => None,
        };

        let Some((cfg, mode, calendars, events, todos, sync_state)) = payload else {
            return;
        };

        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<String> {
                let mut worker_db = Database::open()?;
                SyncEngine::sync_with_mode(&cfg, &mut worker_db, &calendars, &events, &todos, mode)
            })();
            if let Ok(mut s) = sync_state.lock() {
                s.active = false;
                s.stage.clear();
                s.finished_message = Some(match res {
                    Ok(summary) => format!("同步成功：{summary}"),
                    Err(e) => format!("同步失败：{e}"),
                });
            }
        });
    }

    fn spawn_ics_import(state_arc: &Arc<Mutex<AppState>>, path: std::path::PathBuf) {
        let payload = match state_arc.lock() {
            Ok(st) => {
                if st.is_importing() || st.is_syncing() {
                    None
                } else {
                    let imp = Arc::clone(&st.import_state);
                    if let Ok(mut s) = imp.lock() {
                        s.active = true;
                        s.stage = "1/3 正在读取文件并识别多语言编码...".into();
                        s.current = 0;
                        s.total = 100;
                        s.finished_message = None;
                    }
                    Some((st.default_calendar_id(), imp))
                }
            }
            Err(_) => None,
        };
        let Some((default_cal, state_arc_imp)) = payload else {
            return;
        };

        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<String> {
                let content = ical::read_text_file_multilingual(&path)?;
                if let Ok(mut s) = state_arc_imp.lock() {
                    s.stage = "2/3 正在解析 VEVENT 日程与 VTODO 任务...".into();
                    s.current = 10;
                    s.total = 100;
                }
                let imp_p = Arc::clone(&state_arc_imp);
                let (events, todos) =
                    ical::import_from_ics_with_progress(&content, &default_cal, |cur, tot| {
                        if let Ok(mut s) = imp_p.lock() {
                            s.current = cur;
                            s.total = tot;
                        }
                    })?;
                let ev_cnt = events.len();
                let td_cnt = todos.len();
                if let Ok(mut s) = state_arc_imp.lock() {
                    s.stage = format!("3/3 正在批量写入数据库 (共 {} 条)...", ev_cnt + td_cnt);
                    s.current = 0;
                    s.total = (ev_cnt + td_cnt).max(1);
                }
                let mut bg_db = Database::open()?;
                let imp_db = Arc::clone(&state_arc_imp);
                bg_db.bulk_import_with_progress(&[], &events, &todos, |cur, tot| {
                    if let Ok(mut s) = imp_db.lock() {
                        s.current = cur;
                        s.total = tot.max(1);
                    }
                })?;
                Ok(format!(
                    "后台导入完成：共导入 {} 条日程与 {} 条任务",
                    ev_cnt, td_cnt
                ))
            })();

            if let Ok(mut s) = state_arc_imp.lock() {
                s.active = false;
                s.finished_message = Some(match res {
                    Ok(msg) => msg,
                    Err(e) => format!("导入失败: {e}"),
                });
            }
        });
    }

    fn spawn_json_import(state_arc: &Arc<Mutex<AppState>>, path: std::path::PathBuf) {
        let imp_arc = match state_arc.lock() {
            Ok(st) => {
                if st.is_importing() || st.is_syncing() {
                    return;
                }
                let imp = Arc::clone(&st.import_state);
                if let Ok(mut s) = imp.lock() {
                    s.active = true;
                    s.stage = "正在读取并恢复 JSON 全量备份...".into();
                    s.current = 0;
                    s.total = 100;
                    s.finished_message = None;
                }
                imp
            }
            Err(_) => return,
        };

        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<String> {
                let raw = ical::read_text_file_multilingual(&path)?;
                let bundle = ical::import_from_json(&raw)?;
                let mut bg_db = Database::open()?;
                let imp_db = Arc::clone(&imp_arc);
                bg_db.bulk_import_with_progress(
                    &bundle.calendars,
                    &bundle.events,
                    &bundle.todos,
                    |cur, tot| {
                        if let Ok(mut s) = imp_db.lock() {
                            s.current = cur;
                            s.total = tot.max(1);
                        }
                    },
                )?;
                Ok(format!(
                    "JSON 备份恢复完成（{} 个日历、{} 条日程、{} 条任务）",
                    bundle.calendars.len(),
                    bundle.events.len(),
                    bundle.todos.len()
                ))
            })();

            if let Ok(mut s) = imp_arc.lock() {
                s.active = false;
                s.finished_message = Some(match res {
                    Ok(msg) => msg,
                    Err(e) => format!("备份恢复失败: {e}"),
                });
            }
        });
    }
}

fn parse_slint_color(hex: &str) -> Color {
    let cleaned = hex.trim().trim_start_matches('#');
    if cleaned.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&cleaned[0..2], 16),
            u8::from_str_radix(&cleaned[2..4], 16),
            u8::from_str_radix(&cleaned[4..6], 16),
        ) {
            return Color::from_rgb_u8(r, g, b);
        }
    }
    Color::from_rgb_u8(37, 99, 235)
}

fn todo_to_slint(td: &Todo, cal_color: Color, today: NaiveDate) -> TodoSummaryItem {
    let is_overdue = !td.completed && td.due_date.map(|d| d < today).unwrap_or(false);
    let due_text = td
        .due_date
        .map(|d| {
            if is_overdue {
                format!("已逾期 ({d})")
            } else {
                format!("截止: {d}")
            }
        })
        .unwrap_or_default();

    TodoSummaryItem {
        id: td.id.clone().into(),
        title: td.title.clone().into(),
        priority: td.priority as i32,
        completed: td.completed,
        due_text: due_text.into(),
        is_overdue,
        description: td.description.clone().into(),
        cal_color,
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next_month = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap()
    };
    (next_month - Duration::days(1)).day()
}

fn weekday_cn(w: chrono::Weekday) -> &'static str {
    match w {
        chrono::Weekday::Mon => "周一",
        chrono::Weekday::Tue => "周二",
        chrono::Weekday::Wed => "周三",
        chrono::Weekday::Thu => "周四",
        chrono::Weekday::Fri => "周五",
        chrono::Weekday::Sat => "周六",
        chrono::Weekday::Sun => "周日",
    }
}
