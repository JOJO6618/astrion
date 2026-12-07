use super::*;

// Exercise Windows COM and the production vtable without showing a modal window.
fn configure_dialog(class: &Guid, flags: u32, filename: Option<&str>) {
    let _apartment = Apartment::enter().expect("initialize Windows COM apartment");
    let dialog = Com::receive(|out| unsafe {
        CoCreateInstance(class, ptr::null_mut(), 1, &IFILE_DIALOG, out)
    }).expect("create the native IFileDialog interface");
    let table = unsafe { dialog.vtable::<FileDialog>() };
    let mut options = 0;
    unsafe {
        check((table.get_options)(dialog.0, &mut options)).unwrap();
        let requested = options | flags | FORCE_FILESYSTEM;
        check((table.set_options)(dialog.0, requested)).unwrap();
        check((table.get_options)(dialog.0, &mut options)).unwrap();
        assert_eq!(options & requested, requested);
        check((table.set_title)(dialog.0, wide("Astrion regression".as_ref()).as_ptr())).unwrap();
        if let Some(filename) = filename {
            check((table.set_file_name)(dialog.0, wide(filename.as_ref()).as_ptr())).unwrap();
        }
    }
}

#[test]
fn folder_dialog_supports_native_interface_and_options() {
    configure_dialog(&FILE_OPEN_DIALOG, PICK_FOLDERS, None);
}

#[test]
fn save_dialog_supports_native_interface_options_and_filename() {
    configure_dialog(&FILE_SAVE_DIALOG, OVERWRITE_PROMPT | PATH_MUST_EXIST, Some("astrion-test.txt"));
}
