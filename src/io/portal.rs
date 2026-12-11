//! The system's Open and Save pickers (the FileChooser portal, which on
//! Safyre is Safyre Files).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use percent_encoding::percent_decode_str;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

/// A local path from a `file://` address (no host), else None.
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    if !rest.starts_with('/') {
        return None;
    }
    let decoded = percent_decode_str(rest).decode_utf8().ok()?;
    Some(PathBuf::from(decoded.as_ref()))
}

/// Where the portal will post its answer for this sender and token.
pub fn request_path(sender: &str, token: &str) -> String {
    format!(
        "/org/freedesktop/portal/desktop/request/{}/{token}",
        sender.trim_start_matches(':').replace('.', "_")
    )
}

/// The `filters` option, `a(sa(us))`: each `(name, globs)` becomes
/// `(name, [(0, glob)…])`, the globs split at spaces.
fn filters_value(filters: &[(&str, &str)]) -> Value<'static> {
    let v: Vec<(String, Vec<(u32, String)>)> = filters
        .iter()
        .map(|(name, globs)| {
            let globs = globs.split_whitespace().map(|g| (0, g.to_string()));
            (name.to_string(), globs.collect())
        })
        .collect();
    Value::from(v)
}

/// The name of the filter the person chose (`current_filter`, `(sa(us))`).
fn current_filter(results: &HashMap<String, OwnedValue>) -> Option<String> {
    let v = results.get("current_filter")?.try_clone().ok()?;
    let (name, _): (String, Vec<(u32, String)>) = v.try_into().ok()?;
    Some(name)
}

/// Ask the FileChooser portal `method` with `options`; the chosen files
/// and the chosen filter's name.
fn ask(
    method: &str,
    title: &str,
    mut options: HashMap<&str, Value<'_>>,
) -> zbus::Result<Option<(Vec<PathBuf>, Option<String>)>> {
    let conn = Connection::session()?;
    let token = format!("saf3d_{}", std::process::id());
    let sender = conn
        .unique_name()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let path = request_path(&sender, &token);
    let request = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        path.as_str(),
        "org.freedesktop.portal.Request",
    )?;
    let mut answers = request.receive_signal("Response")?;
    options.insert("handle_token", Value::from(token.clone()));
    let chooser = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )?;
    let _handle: OwnedObjectPath = chooser.call(method, &("", title, options))?;
    let Some(msg) = answers.next() else {
        return Ok(None);
    };
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
    if code != 0 {
        return Ok(None);
    }
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
        .unwrap_or_default();
    let files = uris.iter().filter_map(|u| uri_path(u)).collect();
    Ok(Some((files, current_filter(&results))))
}

/// Blocking (run off the window's thread): the file the person chose,
/// offered through `filters` (`(name, "*.a *.b")`). `Ok(None)` if they
/// cancelled; `Err` (in plain words) if there's no picker.
pub fn open_file(title: &str, filters: &[(&str, &str)]) -> Result<Option<PathBuf>, String> {
    let mut o = HashMap::new();
    o.insert("multiple", Value::from(false));
    if !filters.is_empty() {
        o.insert("filters", filters_value(filters));
    }
    o.insert("modal", Value::from(true));
    match ask("OpenFile", title, o) {
        Ok(v) => Ok(v.and_then(|(files, _)| files.into_iter().next())),
        Err(e) => {
            eprintln!("saf3d: no file picker: {e}");
            Err("there's no file picker".into())
        }
    }
}

/// Blocking: where to save, suggesting `name` in `folder`, offered
/// through `filters`; also the chosen filter's name. `Ok(None)` if the
/// person cancelled; `Err` (in plain words) if there's no picker.
pub fn save_file(
    title: &str,
    name: &str,
    folder: Option<&Path>,
    filters: &[(&str, &str)],
) -> Result<Option<(PathBuf, Option<String>)>, String> {
    let mut o = HashMap::new();
    o.insert("current_name", Value::from(name));
    o.insert("modal", Value::from(true));
    if !filters.is_empty() {
        o.insert("filters", filters_value(filters));
    }
    if let Some(f) = folder {
        let mut bytes = f.as_os_str().as_encoded_bytes().to_vec();
        bytes.push(0);
        o.insert("current_folder", Value::from(bytes));
    }
    match ask("SaveFile", title, o) {
        Ok(v) => Ok(v.and_then(|(files, filter)| Some((files.into_iter().next()?, filter)))),
        Err(e) => {
            eprintln!("saf3d: no file picker: {e}");
            Err("there's no file picker".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_become_paths() {
        assert_eq!(
            uri_path("file:///home/a/My%20Cat.png").unwrap(),
            std::path::PathBuf::from("/home/a/My Cat.png")
        );
        assert_eq!(uri_path("https://x/y.png"), None);
        assert_eq!(uri_path("file://host/etc/x"), None);
    }

    #[test]
    fn filters_are_named_globs() {
        let v = filters_value(&[
            ("Pictures (*.png, *.jpg)", "*.png *.jpg"),
            ("OBJ (*.obj)", "*.obj"),
        ]);
        assert_eq!(v.value_signature().to_string(), "a(sa(us))");
        let back: Vec<(String, Vec<(u32, String)>)> = v.try_into().unwrap();
        assert_eq!(
            back,
            vec![
                (
                    "Pictures (*.png, *.jpg)".to_string(),
                    vec![(0, "*.png".to_string()), (0, "*.jpg".to_string())]
                ),
                ("OBJ (*.obj)".to_string(), vec![(0, "*.obj".to_string())]),
            ]
        );
    }

    #[test]
    fn current_filter_names_the_chosen_filter() {
        let mut r = HashMap::new();
        assert_eq!(current_filter(&r), None);
        let chosen = ("OBJ (*.obj)".to_string(), vec![(0u32, "*.obj".to_string())]);
        r.insert(
            "current_filter".to_string(),
            OwnedValue::try_from(Value::from(chosen)).unwrap(),
        );
        assert_eq!(current_filter(&r).as_deref(), Some("OBJ (*.obj)"));
        // Something odd there: no filter.
        r.insert("current_filter".to_string(), OwnedValue::from(7u32));
        assert_eq!(current_filter(&r), None);
    }

    #[test]
    fn request_path_from_sender_and_token() {
        assert_eq!(
            request_path(":1.42", "saf3d_7"),
            "/org/freedesktop/portal/desktop/request/1_42/saf3d_7"
        );
    }
}
