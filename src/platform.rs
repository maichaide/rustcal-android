use std::path::PathBuf;

/// Persistent data root shared by the database and configuration files.
pub fn data_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("RUSTCAL_DATA_DIR") {
        return PathBuf::from(path);
    }

    #[cfg(not(target_os = "android"))]
    {
        if let Some(project) = directories::ProjectDirs::from("io", "rustcal", "RustCal") {
            return project.data_dir().to_path_buf();
        }
    }

    // A deterministic fallback for unusual environments. Android normally sets
    // RUSTCAL_DATA_DIR in android_main before constructing the application.
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir)
        .join("RustCal")
}

pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        data_dir().join("config")
    }
    #[cfg(not(target_os = "android"))]
    {
        directories::ProjectDirs::from("io", "rustcal", "RustCal")
            .map(|p| p.config_dir().to_path_buf())
            .unwrap_or_else(|| data_dir().join("config"))
    }
}

pub fn import_dir() -> PathBuf {
    data_dir().join("import")
}

pub fn export_dir() -> PathBuf {
    data_dir().join("export")
}

pub fn ensure_user_dirs() -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::create_dir_all(config_dir())?;
    std::fs::create_dir_all(import_dir())?;
    std::fs::create_dir_all(export_dir())?;
    Ok(())
}

#[cfg(target_os = "android")]
mod android_clipboard {
    use std::ffi::{c_char, c_void, CString};
    use std::ptr;
    use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

    type JInt = i32;
    type JBoolean = u8;
    type JChar = u16;
    type JSize = i32;
    type JObject = *mut c_void;
    type JClass = *mut c_void;
    type JString = *mut c_void;
    type JMethodID = *mut c_void;

    const JNI_VERSION_1_6: JInt = 0x0001_0006;
    const JNI_OK: JInt = 0;
    const JNI_EDETACHED: JInt = -2;
    const JNI_FALSE: JBoolean = 0;

    #[repr(C)]
    #[derive(Clone, Copy)]
    union JValue {
        z: JBoolean,
        b: i8,
        c: JChar,
        s: i16,
        i: i32,
        j: i64,
        f: f32,
        d: f64,
        l: JObject,
    }

    #[repr(C)]
    struct JNIInvokeInterface {
        reserved0: *mut c_void,
        reserved1: *mut c_void,
        reserved2: *mut c_void,
        destroy_java_vm: extern "C" fn(*mut *const JNIInvokeInterface) -> JInt,
        attach_current_thread: extern "C" fn(
            *mut *const JNIInvokeInterface,
            *mut *mut *const JNINativeInterface,
            *mut c_void,
        ) -> JInt,
        detach_current_thread: extern "C" fn(*mut *const JNIInvokeInterface) -> JInt,
        get_env: extern "C" fn(*mut *const JNIInvokeInterface, *mut *mut c_void, JInt) -> JInt,
        attach_current_thread_as_daemon: extern "C" fn(
            *mut *const JNIInvokeInterface,
            *mut *mut *const JNINativeInterface,
            *mut c_void,
        ) -> JInt,
    }

    #[repr(C)]
    struct JNINativeInterface {
        reserved0: *mut c_void,
        reserved1: *mut c_void,
        reserved2: *mut c_void,
        reserved3: *mut c_void,
        get_version: extern "C" fn(*mut *const JNINativeInterface) -> JInt,
        define_class: *mut c_void,
        find_class: extern "C" fn(*mut *const JNINativeInterface, *const c_char) -> JClass,
        from_reflected_method: *mut c_void,
        from_reflected_field: *mut c_void,
        to_reflected_method: *mut c_void,
        get_superclass: *mut c_void,
        is_assignable_from: *mut c_void,
        from_reflected_field2: *mut c_void,
        throw: *mut c_void,
        throw_new: *mut c_void,
        exception_occurred: extern "C" fn(*mut *const JNINativeInterface) -> JObject,
        exception_describe: *mut c_void,
        exception_clear: extern "C" fn(*mut *const JNINativeInterface),
        fatal_error: *mut c_void,
        push_local_frame: *mut c_void,
        pop_local_frame: *mut c_void,
        new_global_ref: extern "C" fn(*mut *const JNINativeInterface, JObject) -> JObject,
        delete_global_ref: extern "C" fn(*mut *const JNINativeInterface, JObject),
        delete_local_ref: extern "C" fn(*mut *const JNINativeInterface, JObject),
        is_same_object: *mut c_void,
        new_local_ref: *mut c_void,
        ensure_local_capacity: *mut c_void,
        new_object: *mut c_void,
        new_object_v: *mut c_void,
        new_object_a: *mut c_void,
        get_object_class: extern "C" fn(*mut *const JNINativeInterface, JObject) -> JClass,
        is_instance_of: *mut c_void,
        get_method_id: extern "C" fn(
            *mut *const JNINativeInterface,
            JClass,
            *const c_char,
            *const c_char,
        ) -> JMethodID,
        call_object_method: *mut c_void,
        call_object_method_v: *mut c_void,
        call_object_method_a: extern "C" fn(
            *mut *const JNINativeInterface,
            JObject,
            JMethodID,
            *const JValue,
        ) -> JObject,
        call_boolean_method: *mut c_void,
        call_boolean_method_v: *mut c_void,
        call_boolean_method_a: extern "C" fn(
            *mut *const JNINativeInterface,
            JObject,
            JMethodID,
            *const JValue,
        ) -> JBoolean,
        pad_39_161: [*mut c_void; 123],
        new_string: *mut c_void,
        get_string_length: extern "C" fn(*mut *const JNINativeInterface, JString) -> JSize,
        get_string_chars: extern "C" fn(
            *mut *const JNINativeInterface,
            JString,
            *mut JBoolean,
        ) -> *const JChar,
        release_string_chars: extern "C" fn(*mut *const JNINativeInterface, JString, *const JChar),
        new_string_utf: extern "C" fn(*mut *const JNINativeInterface, *const c_char) -> JString,
        get_string_utf_length: *mut c_void,
        get_string_utf_chars: *mut c_void,
        release_string_utf_chars: *mut c_void,
    }

    static JAVA_VM_PTR: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
    static ACTIVITY_GLOBAL_REF: AtomicUsize = AtomicUsize::new(0);

    pub fn init_handles(vm_ptr: *mut c_void, activity_ptr: *mut c_void) {
        JAVA_VM_PTR.store(vm_ptr, Ordering::SeqCst);
        if vm_ptr.is_null() || activity_ptr.is_null() {
            return;
        }
        unsafe {
            let vm = vm_ptr as *mut *const JNIInvokeInterface;
            let mut env: *mut *const JNINativeInterface = ptr::null_mut();
            let mut attached_here = false;

            let status =
                ((**vm).get_env)(vm, &mut env as *mut _ as *mut *mut c_void, JNI_VERSION_1_6);
            if status == JNI_EDETACHED {
                if ((**vm).attach_current_thread)(vm, &mut env, ptr::null_mut()) == JNI_OK {
                    attached_here = true;
                }
            } else if status != JNI_OK {
                return;
            }

            if !env.is_null() {
                let global_ref = ((**env).new_global_ref)(env, activity_ptr);
                if !global_ref.is_null() {
                    ACTIVITY_GLOBAL_REF.store(global_ref as usize, Ordering::SeqCst);
                }
            }

            if attached_here {
                let _ = ((**vm).detach_current_thread)(vm);
            }
        }
    }

    unsafe fn clear_if_exception(env: *mut *const JNINativeInterface) -> bool {
        let exc = ((**env).exception_occurred)(env);
        if !exc.is_null() {
            ((**env).delete_local_ref)(env, exc);
            ((**env).exception_clear)(env);
            true
        } else {
            false
        }
    }

    unsafe fn jstring_to_string(
        env: *mut *const JNINativeInterface,
        jstr: JObject,
    ) -> Option<String> {
        if jstr.is_null() {
            return None;
        }
        let len = ((**env).get_string_length)(env, jstr as JString);
        if len <= 0 {
            return Some(String::new());
        }
        let chars_ptr = ((**env).get_string_chars)(env, jstr as JString, ptr::null_mut());
        if chars_ptr.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(chars_ptr, len as usize);
        let result = String::from_utf16_lossy(slice);
        ((**env).release_string_chars)(env, jstr as JString, chars_ptr);
        Some(result)
    }

    pub fn read_clipboard_text() -> Result<String, String> {
        let vm_ptr = JAVA_VM_PTR.load(Ordering::SeqCst);
        let activity = ACTIVITY_GLOBAL_REF.load(Ordering::SeqCst) as JObject;
        if vm_ptr.is_null() || activity.is_null() {
            return Err("Android JNI 句柄尚未初始化".into());
        }

        unsafe {
            let vm = vm_ptr as *mut *const JNIInvokeInterface;
            let mut env: *mut *const JNINativeInterface = ptr::null_mut();
            let mut attached_here = false;

            let status =
                ((**vm).get_env)(vm, &mut env as *mut _ as *mut *mut c_void, JNI_VERSION_1_6);
            if status == JNI_EDETACHED {
                if ((**vm).attach_current_thread)(vm, &mut env, ptr::null_mut()) != JNI_OK {
                    return Err("无法附加当前线程到 JVM".into());
                }
                attached_here = true;
            } else if status != JNI_OK || env.is_null() {
                return Err(format!("获取 JNIEnv 失败 (code={status})"));
            }

            let out = read_with_env(env, activity);

            if attached_here {
                let _ = ((**vm).detach_current_thread)(vm);
            }
            out
        }
    }

    unsafe fn read_with_env(
        env: *mut *const JNINativeInterface,
        activity: JObject,
    ) -> Result<String, String> {
        let ctx_class = ((**env).get_object_class)(env, activity);
        if ctx_class.is_null() || clear_if_exception(env) {
            return Err("无法获取 Activity 类".into());
        }

        let get_sys_service = CString::new("getSystemService").unwrap();
        let get_sys_service_sig = CString::new("(Ljava/lang/String;)Ljava/lang/Object;").unwrap();
        let mid_get_service = ((**env).get_method_id)(
            env,
            ctx_class,
            get_sys_service.as_ptr(),
            get_sys_service_sig.as_ptr(),
        );
        ((**env).delete_local_ref)(env, ctx_class);
        if mid_get_service.is_null() || clear_if_exception(env) {
            return Err("找不到 getSystemService 方法".into());
        }

        let clip_service_name = CString::new("clipboard").unwrap();
        let j_service_name = ((**env).new_string_utf)(env, clip_service_name.as_ptr());
        if j_service_name.is_null() {
            return Err("创建 clipboard 字符串失败".into());
        }
        let args_1 = [JValue {
            l: j_service_name as JObject,
        }];
        let clipboard_mgr =
            ((**env).call_object_method_a)(env, activity, mid_get_service, args_1.as_ptr());
        ((**env).delete_local_ref)(env, j_service_name);
        if clipboard_mgr.is_null() || clear_if_exception(env) {
            return Err("ClipboardManager 为空".into());
        }

        let cm_class = ((**env).get_object_class)(env, clipboard_mgr);
        if cm_class.is_null() {
            ((**env).delete_local_ref)(env, clipboard_mgr);
            return Err("无法获取 ClipboardManager 类".into());
        }

        let has_primary_name = CString::new("hasPrimaryClip").unwrap();
        let has_primary_sig = CString::new("()Z").unwrap();
        let mid_has_primary = ((**env).get_method_id)(
            env,
            cm_class,
            has_primary_name.as_ptr(),
            has_primary_sig.as_ptr(),
        );
        if mid_has_primary.is_null() || clear_if_exception(env) {
            ((**env).delete_local_ref)(env, cm_class);
            ((**env).delete_local_ref)(env, clipboard_mgr);
            return Err("找不到 hasPrimaryClip 方法".into());
        }
        let has_clip =
            ((**env).call_boolean_method_a)(env, clipboard_mgr, mid_has_primary, ptr::null());
        if clear_if_exception(env) || has_clip == JNI_FALSE {
            ((**env).delete_local_ref)(env, cm_class);
            ((**env).delete_local_ref)(env, clipboard_mgr);
            return Err("剪贴板当前为空".into());
        }

        let get_primary_name = CString::new("getPrimaryClip").unwrap();
        let get_primary_sig = CString::new("()Landroid/content/ClipData;").unwrap();
        let mid_get_primary = ((**env).get_method_id)(
            env,
            cm_class,
            get_primary_name.as_ptr(),
            get_primary_sig.as_ptr(),
        );
        ((**env).delete_local_ref)(env, cm_class);
        if mid_get_primary.is_null() || clear_if_exception(env) {
            ((**env).delete_local_ref)(env, clipboard_mgr);
            return Err("找不到 getPrimaryClip 方法".into());
        }

        let clip_data =
            ((**env).call_object_method_a)(env, clipboard_mgr, mid_get_primary, ptr::null());
        ((**env).delete_local_ref)(env, clipboard_mgr);
        if clip_data.is_null() || clear_if_exception(env) {
            return Err("无法读取 ClipData（可能受系统后台剪贴板限制）".into());
        }

        let cd_class = ((**env).get_object_class)(env, clip_data);
        let get_item_name = CString::new("getItemAt").unwrap();
        let get_item_sig = CString::new("(I)Landroid/content/ClipData$Item;").unwrap();
        let mid_get_item = ((**env).get_method_id)(
            env,
            cd_class,
            get_item_name.as_ptr(),
            get_item_sig.as_ptr(),
        );
        ((**env).delete_local_ref)(env, cd_class);
        if mid_get_item.is_null() || clear_if_exception(env) {
            ((**env).delete_local_ref)(env, clip_data);
            return Err("找不到 ClipData.getItemAt".into());
        }

        let item_args = [JValue { i: 0 }];
        let item = ((**env).call_object_method_a)(env, clip_data, mid_get_item, item_args.as_ptr());
        ((**env).delete_local_ref)(env, clip_data);
        if item.is_null() || clear_if_exception(env) {
            return Err("剪贴板条目为空".into());
        }

        let item_class = ((**env).get_object_class)(env, item);
        let coerce_name = CString::new("coerceToText").unwrap();
        let coerce_sig =
            CString::new("(Landroid/content/Context;)Ljava/lang/CharSequence;").unwrap();
        let mid_coerce = ((**env).get_method_id)(
            env,
            item_class,
            coerce_name.as_ptr(),
            coerce_sig.as_ptr(),
        );
        ((**env).delete_local_ref)(env, item_class);
        if mid_coerce.is_null() || clear_if_exception(env) {
            ((**env).delete_local_ref)(env, item);
            return Err("找不到 coerceToText".into());
        }

        let coerce_args = [JValue { l: activity }];
        let char_seq =
            ((**env).call_object_method_a)(env, item, mid_coerce, coerce_args.as_ptr());
        ((**env).delete_local_ref)(env, item);
        if char_seq.is_null() || clear_if_exception(env) {
            return Err("剪贴板内容无文本".into());
        }

        let cs_class = ((**env).get_object_class)(env, char_seq);
        let to_str_name = CString::new("toString").unwrap();
        let to_str_sig = CString::new("()Ljava/lang/String;").unwrap();
        let mid_to_str = ((**env).get_method_id)(
            env,
            cs_class,
            to_str_name.as_ptr(),
            to_str_sig.as_ptr(),
        );
        ((**env).delete_local_ref)(env, cs_class);
        if mid_to_str.is_null() || clear_if_exception(env) {
            ((**env).delete_local_ref)(env, char_seq);
            return Err("CharSequence.toString 失败".into());
        }

        let j_text = ((**env).call_object_method_a)(env, char_seq, mid_to_str, ptr::null());
        ((**env).delete_local_ref)(env, char_seq);
        if j_text.is_null() || clear_if_exception(env) {
            return Err("转换为字符串失败".into());
        }

        let text = jstring_to_string(env, j_text);
        ((**env).delete_local_ref)(env, j_text);
        text.ok_or_else(|| "解码剪贴板文本失败".into())
    }
}

pub fn init_android_handles(
    _vm_ptr: *mut std::ffi::c_void,
    _activity_ptr: *mut std::ffi::c_void,
) {
    #[cfg(target_os = "android")]
    android_clipboard::init_handles(_vm_ptr, _activity_ptr);
}

pub fn read_system_clipboard_text() -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        android_clipboard::read_clipboard_text()
    }
    #[cfg(not(target_os = "android"))]
    {
        Err("仅 Android 平台使用此 JNI 剪贴板读取接口".into())
    }
}