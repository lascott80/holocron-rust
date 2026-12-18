//! Windows Taskbar Jump List via Win32 COM `ICustomDestinationList` + `IShellLinkW`.
//! Adds Tasks ("New Note", "Today’s Note", "Quick Capture") and up to 8 recent notes.

pub fn update_jump_list(recent_notes: &[(String, String)]) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::PROPERTYKEY;
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
        use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
        use windows::Win32::UI::Shell::{
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            ShellLink,
        };
        use windows_core::{GUID, HSTRING, Interface};

        // PKEY_Title: {F29F85E0-4FF9-1068-AB91-08002B27B3D9}, PID 2
        const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
            fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9),
            pid: 2,
        };

        let Ok(exe) = std::env::current_exe() else { return };
        let exe_str = exe.to_string_lossy().to_string();

        let make_link = |title: &str, args: &str| -> Option<IShellLinkW> {
            unsafe {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                link.SetPath(&HSTRING::from(&exe_str)).ok()?;
                link.SetArguments(&HSTRING::from(args)).ok()?;
                link.SetDescription(&HSTRING::from(title)).ok()?;
                link.SetIconLocation(&HSTRING::from(&exe_str), 0).ok()?;
                let store: IPropertyStore = link.cast().ok()?;
                let pv = PROPVARIANT::from(title);
                store.SetValue(&PKEY_TITLE, &pv).ok()?;
                store.Commit().ok()?;
                Some(link)
            }
        };

        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(list): Result<ICustomDestinationList, _> =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            let mut min_slots = 0u32;
            let Ok(_removed): Result<IObjectArray, _> = list.BeginList(&mut min_slots) else {
                return;
            };

            // 1. User Tasks
            if let Ok(tasks) =
                CoCreateInstance::<_, IObjectCollection>(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)
            {
                for (title, args) in [
                    ("New Note", "--new-note"),
                    ("Today’s Note", "--today"),
                    ("Quick Capture", "--capture"),
                ] {
                    if let Some(link) = make_link(title, args) {
                        let _ = tasks.AddObject(&link);
                    }
                }
                if let Ok(arr) = tasks.cast::<IObjectArray>() {
                    let _ = list.AddUserTasks(&arr);
                }
            }

            // 2. Recent Notes category
            if !recent_notes.is_empty() {
                if let Ok(recents) =
                    CoCreateInstance::<_, IObjectCollection>(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)
                {
                    for (title, file) in recent_notes.iter().take(8) {
                        let arg = format!("--open=\"{file}\"");
                        if let Some(link) = make_link(title, &arg) {
                            let _ = recents.AddObject(&link);
                        }
                    }
                    if let Ok(arr) = recents.cast::<IObjectArray>() {
                        let _ = list.AppendCategory(&HSTRING::from("Recent Notes"), &arr);
                    }
                }
            }

            let _ = list.CommitList();
        }
    }

    #[cfg(not(windows))]
    {
        let _ = recent_notes;
    }
}
