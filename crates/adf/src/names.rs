#[must_use]
pub fn kind_name(kind: &str) -> String {
    let listed = match kind {
        "panel" => "Panel",
        "table" => "Table",
        "media" | "mediaSingle" | "mediaGroup" | "mediaInline" => "Image",
        "inlineCard" | "blockCard" | "embedCard" => "Link card",
        "expand" | "nestedExpand" => "Expand",
        "layoutSection" | "layoutColumn" => "Layout",
        "emoji" => "Emoji",
        "status" => "Status",
        "date" => "Date",
        "decisionList" | "decisionItem" => "Decision",
        "extension" | "bodiedExtension" | "inlineExtension" => "Macro",
        "" => "Content",
        _ => return split_name(kind),
    };
    listed.to_owned()
}

fn split_name(kind: &str) -> String {
    let mut name = String::new();
    for letter in kind.chars() {
        if letter.is_uppercase() && !name.is_empty() {
            name.push(' ');
        }
        name.extend(letter.to_lowercase());
    }
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_type_of_the_naming_table_reads_its_table_name() {
        let table = [
            ("panel", "Panel"),
            ("table", "Table"),
            ("media", "Image"),
            ("mediaSingle", "Image"),
            ("mediaGroup", "Image"),
            ("mediaInline", "Image"),
            ("inlineCard", "Link card"),
            ("blockCard", "Link card"),
            ("embedCard", "Link card"),
            ("expand", "Expand"),
            ("nestedExpand", "Expand"),
            ("layoutSection", "Layout"),
            ("layoutColumn", "Layout"),
            ("emoji", "Emoji"),
            ("status", "Status"),
            ("date", "Date"),
            ("decisionList", "Decision"),
            ("decisionItem", "Decision"),
            ("extension", "Macro"),
            ("bodiedExtension", "Macro"),
            ("inlineExtension", "Macro"),
        ];
        for (kind, name) in table {
            assert_eq!(kind_name(kind), name, "{kind}");
        }
    }

    #[test]
    fn an_unlisted_type_splits_at_each_capital() {
        let cases = [
            ("someNewNode", "Some new node"),
            ("someXMLNode", "Some x m l node"),
            ("widget", "Widget"),
            ("unknownWidget", "Unknown widget"),
            ("Widget", "Widget"),
            ("", "Content"),
        ];
        for (kind, name) in cases {
            assert_eq!(kind_name(kind), name, "{kind:?}");
        }
    }
}
