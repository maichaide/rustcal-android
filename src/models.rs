use chrono::{Datelike, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Calendar {
    pub id: String,
    pub name: String,
    pub color: String,
    pub account_type: String,
    pub is_visible: bool,
    pub sync_url: Option<String>,
}

/// 日程重要/紧急程度分类（对应月视图颜色横条）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum EventUrgency {
    ImportantUrgent,    // 红色：重要紧急
    ImportantNotUrgent, // 紫色：重要但不紧急
    NormalNotUrgent,    // 蓝色：一般且不紧急
    NormalUrgent,       // 黄色：一般但紧急
    ReminderOnly,       // 黑色：仅供提醒
}

impl EventUrgency {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventUrgency::ImportantUrgent => "IMPORTANT_URGENT",
            EventUrgency::ImportantNotUrgent => "IMPORTANT_NOT_URGENT",
            EventUrgency::NormalNotUrgent => "NORMAL_NOT_URGENT",
            EventUrgency::NormalUrgent => "NORMAL_URGENT",
            EventUrgency::ReminderOnly => "REMINDER_ONLY",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_uppercase().as_str() {
            "IMPORTANT_URGENT" => EventUrgency::ImportantUrgent,
            "IMPORTANT_NOT_URGENT" => EventUrgency::ImportantNotUrgent,
            "NORMAL_NOT_URGENT" => EventUrgency::NormalNotUrgent,
            "NORMAL_URGENT" => EventUrgency::NormalUrgent,
            "REMINDER_ONLY" => EventUrgency::ReminderOnly,
            _ => EventUrgency::NormalNotUrgent,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            EventUrgency::ImportantUrgent => "🔴 重要且紧急 (红)",
            EventUrgency::ImportantNotUrgent => "🟣 重要但不紧急 (紫)",
            EventUrgency::NormalNotUrgent => "🔵 一般且不紧急 (蓝)",
            EventUrgency::NormalUrgent => "🟡 一般但紧急 (黄)",
            EventUrgency::ReminderOnly => "⚫ 仅供提醒 (黑)",
        }
    }

    pub fn bar_hex(&self) -> &'static str {
        match self {
            EventUrgency::ImportantUrgent => "#DC2626",    // 红色
            EventUrgency::ImportantNotUrgent => "#7C3AED", // 紫色
            EventUrgency::NormalNotUrgent => "#2563EB",    // 蓝色
            EventUrgency::NormalUrgent => "#EAB308",       // 黄色
            EventUrgency::ReminderOnly => "#111827",       // 黑色
        }
    }

    pub fn all() -> [EventUrgency; 5] {
        [
            EventUrgency::ImportantUrgent,
            EventUrgency::ImportantNotUrgent,
            EventUrgency::NormalNotUrgent,
            EventUrgency::NormalUrgent,
            EventUrgency::ReminderOnly,
        ]
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Recurrence {
    None,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Recurrence {
    pub fn as_str(&self) -> &'static str {
        match self {
            Recurrence::None => "NONE",
            Recurrence::Daily => "DAILY",
            Recurrence::Weekly => "WEEKLY",
            Recurrence::Monthly => "MONTHLY",
            Recurrence::Yearly => "YEARLY",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.to_uppercase().as_str() {
            "DAILY" => Recurrence::Daily,
            "WEEKLY" => Recurrence::Weekly,
            "MONTHLY" => Recurrence::Monthly,
            "YEARLY" => Recurrence::Yearly,
            _ => Recurrence::None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Recurrence::None => "不重复",
            Recurrence::Daily => "每天",
            Recurrence::Weekly => "每周",
            Recurrence::Monthly => "每月",
            Recurrence::Yearly => "每年",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub calendar_id: String,
    pub summary: String,
    pub description: String,
    pub start_time: NaiveDateTime,
    pub end_time: NaiveDateTime,
    pub is_all_day: bool,
    pub recurrence: Recurrence,
    pub exception_dates: Vec<NaiveDate>,
    /// 重复系列最后一次允许发生的日期；None 表示不设结束日期。
    #[serde(default)]
    pub recurrence_until: Option<NaiveDate>,
    pub reminder_minutes: Option<i64>,
    #[serde(default = "default_urgency")]
    pub urgency: EventUrgency,
}

fn default_urgency() -> EventUrgency {
    EventUrgency::NormalNotUrgent
}

impl Event {
    /// 返回覆盖显示日期的重复实例开始日期（普通跨天日程则返回自身开始日期）。
    pub fn occurrence_start_on(&self, date: NaiveDate) -> Option<NaiveDate> {
        let start_date = self.start_time.date();
        let end_date = self.end_time.date();
        if date < start_date { return None; }
        let duration_days = (end_date - start_date).num_days().max(0);
        for offset in 0..=duration_days {
            let occurrence_start = date - chrono::Duration::days(offset);
            if occurrence_start < start_date
                || self.recurrence_until.map(|until| occurrence_start > until).unwrap_or(false)
                || self.exception_dates.contains(&occurrence_start)
            { continue; }
            let matches = match self.recurrence {
                Recurrence::None => occurrence_start == start_date,
                Recurrence::Daily => true,
                Recurrence::Weekly => occurrence_start.weekday() == start_date.weekday(),
                Recurrence::Monthly => occurrence_start.day() == start_date.day(),
                Recurrence::Yearly => occurrence_start.month() == start_date.month() && occurrence_start.day() == start_date.day(),
            };
            if matches { return Some(occurrence_start); }
        }
        None
    }

    /// 判断某日是否为重复实例的起始日，用于月视图绘制跨格连续色条。
    pub fn is_occurrence_start(&self, date: NaiveDate) -> bool {
        if date < self.start_time.date()
            || self.recurrence_until.map(|until| date > until).unwrap_or(false)
            || self.exception_dates.contains(&date)
        { return false; }
        match self.recurrence {
            Recurrence::None => date == self.start_time.date(),
            Recurrence::Daily => true,
            Recurrence::Weekly => date.weekday() == self.start_time.date().weekday(),
            Recurrence::Monthly => date.day() == self.start_time.date().day(),
            Recurrence::Yearly => date.month() == self.start_time.date().month() && date.day() == self.start_time.date().day(),
        }
    }

    pub fn occurs_on(&self, date: NaiveDate) -> bool {
        self.occurrence_start_on(date).is_some()
    }

    pub fn conflicts_with(&self, other: &Event, date: NaiveDate) -> bool {
        if self.id == other.id || self.is_all_day || other.is_all_day {
            return false;
        }
        if !self.occurs_on(date) || !other.occurs_on(date) {
            return false;
        }
        let s1 = self.start_time.time();
        let e1 = self.end_time.time();
        let s2 = other.start_time.time();
        let e2 = other.end_time.time();
        s1 < e2 && s2 < e1
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Todo {
    pub id: String,
    pub calendar_id: String,
    pub title: String,
    pub description: String,
    pub priority: u8,
    pub completed: bool,
    pub due_date: Option<NaiveDate>,
}

/// 界面前景字体色与背景色配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeConfig {
    pub fg_color: String,
    pub bg_color: String,
    pub month_cell_transparent: bool,
    pub month_cell_bg_color: String,
    pub month_date_fg_color: String,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            fg_color: "#000000".to_string(),
            bg_color: "#FFFFFF".to_string(),
            month_cell_transparent: true,
            month_cell_bg_color: "#F8FAFC".to_string(),
            month_date_fg_color: "#000000".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupBundle {
    pub version: String,
    pub calendars: Vec<Calendar>,
    pub events: Vec<Event>,
    pub todos: Vec<Todo>,
}


#[cfg(test)]
mod recurrence_tests {
    use super::*;
    use chrono::NaiveDate;

    fn sample(recurrence: Recurrence) -> Event {
        let start = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let end = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap().and_hms_opt(18, 0, 0).unwrap();
        Event {
            id: "test".into(), calendar_id: "cal".into(), summary: "跨天测试".into(),
            description: String::new(), start_time: start, end_time: end, is_all_day: false,
            recurrence, exception_dates: vec![], recurrence_until: None,
            reminder_minutes: None, urgency: EventUrgency::NormalNotUrgent,
        }
    }

    #[test]
    fn ordinary_multiday_event_is_visible_on_each_inclusive_day() {
        let event = sample(Recurrence::None);
        for day in 13..=15 {
            assert!(event.occurs_on(NaiveDate::from_ymd_opt(2026, 12, day).unwrap()));
        }
        assert!(!event.occurs_on(NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()));
    }

    #[test]
    fn weekly_multiday_event_repeats_as_a_complete_span() {
        let event = sample(Recurrence::Weekly);
        assert!(event.occurs_on(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()));
        assert!(event.occurs_on(NaiveDate::from_ymd_opt(2026, 12, 22).unwrap()));
        assert!(!event.occurs_on(NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()));
    }

    #[test]
    fn recurrence_until_limits_instance_start_dates() {
        let mut event = sample(Recurrence::Daily);
        event.recurrence_until = Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
        assert!(event.occurs_on(NaiveDate::from_ymd_opt(2026, 12, 17).unwrap()));
        assert!(!event.occurs_on(NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()));
    }
}
