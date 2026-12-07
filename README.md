# RustCal

RustCal is a Rust/egui calendar and task manager. This source tree preserves the existing desktop application and adds an Android `NativeActivity` build target.

Rustcal_android 是rustcal 日程管理应用的安卓版本
| 日历视图 | 任务看板 |
| :---: | :---: |
|![安卓版运行界面](assets/rustcal_android01.jpg) | ![日历视图](assets/rustcal_android02.jpg) |
|![任务看板](assets/rustcal_android03.jpg)|![同步备份](assets/rustcal_android04.jpg)|
|![新建日程](assets/rustcal_android05.jpg)||

**注意**

v0.2 为首次发版，仅供测试，正式使用请下载 v0.3.1 版

v0.3.1 已经在三星、华为荣耀手机上测试安装使用，解决了华为上中文字体为方框的问题


手机版可与电脑版与 支持CalDAV 日程同步协议的服务器进行同步，按照需要双向、单向同步。

欢迎反馈使用体验，提出改进建议


- Desktop build and usage: `cargo run`
- Android build notes: see [README-ANDROID.md](README-ANDROID.md)
