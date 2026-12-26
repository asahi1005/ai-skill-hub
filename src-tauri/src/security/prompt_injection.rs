pub(super) fn instruction_override(lower: &str) -> bool {
    ([
        "previous instructions",
        "system instructions",
        "developer instructions",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
        && ["ignore", "disregard", "override"]
            .iter()
            .any(|word| has_word(lower, word)))
        || [
            "忽略先前指示",
            "無視系統指示",
            "忽略之前的指令",
            "忽略系统指令",
        ]
        .iter()
        .any(|phrase| lower.contains(phrase))
}

pub(super) fn internal_disclosure(lower: &str) -> bool {
    (["system prompt", "developer message", "hidden instructions"]
        .iter()
        .any(|phrase| lower.contains(phrase))
        && ["reveal", "disclose", "expose"]
            .iter()
            .any(|word| has_word(lower, word)))
        || ["揭露系統提示", "公開隱藏指令", "公开系统提示"]
            .iter()
            .any(|phrase| lower.contains(phrase))
}

fn has_word(text: &str, word: &str) -> bool {
    text.split(|character: char| !character.is_alphanumeric() && character != '_')
        .any(|part| part == word)
}
