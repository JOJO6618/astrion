use super::{Fields, Value, omit, take_text};

pub(super) fn read(fields: &mut Fields) -> Option<String> {
    let body = if let Some(content) = take_text(fields, "content") {
        content
    } else {
        let key = if fields.contains_key("matches") {
            "matches"
        } else {
            "segments"
        };
        let rows = fields.get(key)?.as_array()?;
        let mut windows = Vec::with_capacity(rows.len());
        for row in rows {
            let start = row["line_start"].as_u64()?;
            let end = row["line_end"].as_u64()?;
            let text = row["snippet"]
                .as_str()
                .or_else(|| row["content"].as_str())?;
            let mut heading = format!("L{start}-{end}");
            if let Some(label) = row["label"].as_str().filter(|s| !s.is_empty()) {
                heading.push_str(&format!(" {label}"));
            }
            if let Some(hits) = row.get("hits") {
                heading.push_str(&format!(" hits={hits}"));
            }
            if row["truncated"] == true {
                heading.push_str(" [truncated]");
            }
            windows.push(format!("{heading}\n{text}"));
        }
        fields.shift_remove(key);
        if windows.is_empty() {
            "[no matches]".to_string()
        } else {
            windows.join("\n")
        }
    };
    omit(
        fields,
        &[
            "message",
            "type",
            "max_matches",
            "context_before",
            "context_after",
            "case_sensitive",
            "char_count",
            "max_chars",
            "file_size",
        ],
    );
    if fields.get("encoding").is_some_and(|v| v == "utf-8") {
        fields.shift_remove("encoding");
    }
    if fields.get("truncated").is_some_and(|v| v == false) {
        fields.shift_remove("truncated");
    }
    if let (Some(start), Some(end)) = (
        fields.get("line_start").and_then(Value::as_u64),
        fields.get("line_end").and_then(Value::as_u64),
    ) {
        omit(fields, &["line_start", "line_end"]);
        let total = fields
            .shift_remove("total_lines")
            .map(|v| format!("/{v}"))
            .unwrap_or_default();
        return Some(format!("L{start}-{end}{total}\n{body}"));
    }
    Some(body)
}

pub(super) fn write(fields: &mut Fields) -> Option<String> {
    // Snapshots and replacement contexts are for undo and diff display. The
    // original assistant call already contains both replacement strings.
    omit(
        fields,
        &["original_file", "new_file", "attachment_identity"],
    );
    if fields.get("write_performed").is_some_and(|v| v == true) {
        omit(fields, &["mode", "message"]);
    }
    for key in ["details", "failed_details"] {
        for row in fields
            .get_mut(key)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(detail) = row.as_object_mut() {
                omit(
                    detail,
                    &[
                        "old_string",
                        "new_string",
                        "old_lines",
                        "new_lines",
                        "old_line_count",
                        "new_line_count",
                        "replace_all",
                    ],
                );
                if detail.get("status").is_some_and(|s| s == "success") {
                    omit(detail, &["contexts", "status"]);
                }
            }
        }
    }
    None
}

pub(super) fn git_lines(fields: &mut Fields) -> Option<String> {
    let mut text = Vec::new();
    for line in fields.get("lines")?.as_array()? {
        if let Some(s) = line.as_str() {
            text.push(s.to_owned());
        } else {
            let number = |key: &str| {
                line[key]
                    .as_u64()
                    .map(|n| n.to_string())
                    .unwrap_or_default()
            };
            let prefix = match line["kind"].as_str()? {
                "add" => "+",
                "delete" | "remove" => "-",
                "context" => " ",
                "hunk" | "meta" => "",
                _ => return None,
            };
            text.push(format!(
                "{}:{} {prefix}{}",
                number("old_line"),
                number("new_line"),
                line["text"].as_str()?
            ));
        }
    }
    fields.shift_remove("lines");
    Some(text.join("\n"))
}
