#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Project,
    IssueType,
    StatusCategory,
    Status,
    Updated,
    Parent,
    Labels,
    Assignee,
    Priority,
    Sprint,
    Key,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    In,
    NotIn,
    Ge,
    Gt,
    Le,
    Lt,
    Contains,
    Is,
    IsNot,
}

impl Cmp {
    #[must_use]
    pub fn is_negative(self) -> bool {
        matches!(self, Self::Ne | Self::NotIn | Self::IsNot)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub field: Field,
    pub cmp: Cmp,
    pub values: Vec<String>,
    pub seconds: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderField {
    Rank,
    Priority,
    Updated,
    Created,
    Status,
    Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Order {
    pub field: OrderField,
    pub descending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub filters: Vec<Filter>,
    pub either: Vec<Vec<Vec<Filter>>>,
    pub order: Vec<Order>,
}

impl Query {
    pub fn group_leaves(&self) -> impl Iterator<Item = &Filter> {
        self.either.iter().flatten().flatten()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JqlError {
    Unbounded,
    Invalid(String),
    Outside(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Quoted(String),
    Op(&'static str),
}

fn invalid(detail: impl AsRef<str>) -> JqlError {
    JqlError::Invalid(format!("Error in the JQL Query: {}", detail.as_ref()))
}

fn tokenize(text: &str) -> Result<Vec<Token>, JqlError> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let next = chars.get(at + 1).copied();
        if c.is_whitespace() {
            at += 1;
        } else if c == '"' || c == '\'' {
            let (value, end) = quoted(&chars, at)?;
            tokens.push(Token::Quoted(value));
            at = end + 1;
        } else if let Some((op, width)) = operator(c, next) {
            tokens.push(Token::Op(op));
            at += width;
        } else if c == '!' {
            return Err(invalid("Unexpected character '!'."));
        } else {
            let mut end = at;
            while end < chars.len() && !is_boundary(chars[end]) {
                end += 1;
            }
            tokens.push(Token::Word(chars[at..end].iter().collect()));
            at = end;
        }
    }
    Ok(tokens)
}

fn quoted(chars: &[char], open: usize) -> Result<(String, usize), JqlError> {
    let quote = chars[open];
    let mut value = String::new();
    let mut at = open + 1;
    while let Some(&c) = chars.get(at) {
        match (c, chars.get(at + 1).copied()) {
            ('\\', Some(next)) if next == quote || next == '\\' => {
                value.push(next);
                at += 2;
            }
            _ if c == quote => return Ok((value, at)),
            _ => {
                value.push(c);
                at += 1;
            }
        }
    }
    Err(invalid("The quoted string is not terminated."))
}

fn operator(c: char, next: Option<char>) -> Option<(&'static str, usize)> {
    match (c, next) {
        ('(', _) => Some(("(", 1)),
        (')', _) => Some((")", 1)),
        (',', _) => Some((",", 1)),
        ('=', _) => Some(("=", 1)),
        ('~', _) => Some(("~", 1)),
        ('!', Some('=')) => Some(("!=", 2)),
        ('>', Some('=')) => Some((">=", 2)),
        ('>', _) => Some((">", 1)),
        ('<', Some('=')) => Some(("<=", 2)),
        ('<', _) => Some(("<", 1)),
        _ => None,
    }
}

fn is_boundary(c: char) -> bool {
    c.is_whitespace() || "(),=!<>~\"'".contains(c)
}

fn is_word(token: &Token, expected: &str) -> bool {
    matches!(token, Token::Word(word) if word.eq_ignore_ascii_case(expected))
}

const STANDARD_TYPES: [&str; 3] = ["Bug", "Story", "Task"];

fn expand_standard_types(tokens: &[Token]) -> Vec<Token> {
    let mut expanded = Vec::with_capacity(tokens.len());
    let mut at = 0;
    while at < tokens.len() {
        let call = is_word(&tokens[at], "standardIssueTypes")
            && tokens.get(at + 1) == Some(&Token::Op("("))
            && tokens.get(at + 2) == Some(&Token::Op(")"));
        if call {
            expanded.push(Token::Op("("));
            for (index, name) in STANDARD_TYPES.iter().enumerate() {
                if index > 0 {
                    expanded.push(Token::Op(","));
                }
                expanded.push(Token::Word((*name).to_string()));
            }
            expanded.push(Token::Op(")"));
            at += 3;
        } else {
            expanded.push(tokens[at].clone());
            at += 1;
        }
    }
    expanded
}

pub fn parse(text: &str) -> Result<Query, JqlError> {
    let tokens = expand_standard_types(&tokenize(text)?);
    let split = tokens
        .windows(2)
        .position(|pair| is_word(&pair[0], "order") && is_word(&pair[1], "by"));
    let (clauses, ordering) = match split {
        Some(at) => (&tokens[..at], &tokens[at + 2..]),
        None => (&tokens[..], &tokens[0..0]),
    };
    if clauses.is_empty() {
        return Err(JqlError::Unbounded);
    }
    let (filters, either) = parse_filters(clauses)?;
    let order = if split.is_some() {
        parse_order(ordering)?
    } else {
        Vec::new()
    };
    Ok(Query {
        filters,
        either,
        order,
    })
}

const ONE_FIELD_OR: &str = "The fake Jira takes OR only between clauses of one field.";

type Parsed = (Vec<Filter>, Vec<Vec<Vec<Filter>>>);

fn parse_filters(tokens: &[Token]) -> Result<Parsed, JqlError> {
    let mut filters = Vec::new();
    let mut either = Vec::new();
    let mut at = 0;
    loop {
        if tokens.get(at) == Some(&Token::Op("(")) {
            let end = closing(tokens, at)?;
            let (inner, groups) = parse_group(&tokens[at + 1..end])?;
            filters.extend(inner);
            either.extend(groups);
            at = end + 1;
        } else {
            let (filter, used) = parse_filter(&tokens[at..])?;
            filters.push(filter);
            at += used;
        }
        match tokens.get(at) {
            None => return Ok((filters, either)),
            Some(token) if is_word(token, "and") => at += 1,
            Some(token) if is_word(token, "or") => return Err(invalid(ONE_FIELD_OR)),
            Some(_) => return Err(invalid("Expected 'AND' or 'ORDER BY'.")),
        }
    }
}

fn parse_group(tokens: &[Token]) -> Result<Parsed, JqlError> {
    let parts = split_or(tokens);
    if parts.len() == 1 {
        return parse_filters(tokens);
    }
    let mut conjunctions = Vec::new();
    for part in parts {
        conjunctions.push(match part.first() {
            Some(Token::Word(_)) => conjunction(part)?,
            Some(Token::Op("(")) => wrapped_conjunction(part)?,
            _ => return Err(invalid(ONE_FIELD_OR)),
        });
    }
    let leaves = || conjunctions.iter().flatten();
    let field = leaves().next().map(|leaf| leaf.field);
    let only_key_and_text = leaves().all(|leaf| matches!(leaf.field, Field::Key | Field::Text));
    if !only_key_and_text && leaves().any(|leaf| Some(leaf.field) != field) {
        return Err(invalid(ONE_FIELD_OR));
    }
    Ok((Vec::new(), vec![conjunctions]))
}

fn conjunction(part: &[Token]) -> Result<Vec<Filter>, JqlError> {
    match parse_filters(part)? {
        (filters, groups) if groups.is_empty() => Ok(filters),
        _ => Err(invalid(ONE_FIELD_OR)),
    }
}

fn wrapped_conjunction(part: &[Token]) -> Result<Vec<Filter>, JqlError> {
    if closing(part, 0)? + 1 != part.len() {
        return Err(invalid(ONE_FIELD_OR));
    }
    let leaves = conjunction(&part[1..part.len() - 1])?;
    if leaves.len() < 2 {
        return Err(invalid(ONE_FIELD_OR));
    }
    Ok(leaves)
}

fn split_or(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0_usize, 0);
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Op("(") => depth += 1,
            Token::Op(")") => depth = depth.saturating_sub(1),
            _ if depth == 0 && is_word(token, "or") => {
                parts.push(&tokens[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&tokens[start..]);
    parts
}

fn closing(tokens: &[Token], open: usize) -> Result<usize, JqlError> {
    let mut depth = 0_usize;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token {
            Token::Op("(") => depth += 1,
            Token::Op(")") => {
                depth -= 1;
                if depth == 0 {
                    return Ok(at);
                }
            }
            Token::Word(_) | Token::Quoted(_) | Token::Op(_) => {}
        }
    }
    Err(invalid("Expected ')'."))
}

fn parse_filter(tokens: &[Token]) -> Result<(Filter, usize), JqlError> {
    let Some(Token::Word(name)) = tokens.first() else {
        return Err(invalid("Expected a field name."));
    };
    let field = field_named(name)?;
    let (cmp, mut used) = parse_cmp(&tokens[1..])?;
    used += 1;
    let (values, taken) = if matches!(cmp, Cmp::In | Cmp::NotIn) {
        parse_list(&tokens[used..])?
    } else {
        let value = single(tokens.get(used))?;
        (vec![value], 1)
    };
    used += taken;
    let seconds = check(field, name, cmp, &values)?;
    Ok((
        Filter {
            field,
            cmp,
            values,
            seconds,
        },
        used,
    ))
}

const OUTSIDE: [&str; 23] = [
    "summary",
    "description",
    "comment",
    "environment",
    "reporter",
    "creator",
    "created",
    "resolved",
    "resolution",
    "resolutiondate",
    "duedate",
    "due",
    "fixversion",
    "affectedversion",
    "component",
    "votes",
    "watcher",
    "worklogdate",
    "timespent",
    "lastviewed",
    "attachments",
    "filter",
    "issuekey",
];

fn field_named(name: &str) -> Result<Field, JqlError> {
    match name.to_ascii_lowercase().as_str() {
        "project" => Ok(Field::Project),
        "issuetype" | "type" => Ok(Field::IssueType),
        "statuscategory" => Ok(Field::StatusCategory),
        "status" => Ok(Field::Status),
        "updated" => Ok(Field::Updated),
        "parent" => Ok(Field::Parent),
        "labels" | "label" => Ok(Field::Labels),
        "assignee" => Ok(Field::Assignee),
        "priority" => Ok(Field::Priority),
        "sprint" => Ok(Field::Sprint),
        "key" => Ok(Field::Key),
        "text" => Ok(Field::Text),
        known if OUTSIDE.contains(&known) => Err(JqlError::Outside(name.to_owned())),
        _ => Err(invalid(format!(
            "Field '{name}' does not exist or you do not have permission to view it."
        ))),
    }
}

fn parse_cmp(tokens: &[Token]) -> Result<(Cmp, usize), JqlError> {
    match tokens.first() {
        Some(Token::Op("=")) => Ok((Cmp::Eq, 1)),
        Some(Token::Op("!=")) => Ok((Cmp::Ne, 1)),
        Some(Token::Op(">=")) => Ok((Cmp::Ge, 1)),
        Some(Token::Op(">")) => Ok((Cmp::Gt, 1)),
        Some(Token::Op("<=")) => Ok((Cmp::Le, 1)),
        Some(Token::Op("<")) => Ok((Cmp::Lt, 1)),
        Some(Token::Op("~")) => Ok((Cmp::Contains, 1)),
        Some(token) if is_word(token, "is") => {
            if tokens.get(1).is_some_and(|t| is_word(t, "not")) {
                Ok((Cmp::IsNot, 2))
            } else {
                Ok((Cmp::Is, 1))
            }
        }
        Some(token) if is_word(token, "in") => Ok((Cmp::In, 1)),
        Some(token) if is_word(token, "not") && tokens.get(1).is_some_and(|t| is_word(t, "in")) => {
            Ok((Cmp::NotIn, 2))
        }
        _ => Err(invalid("Expected an operator.")),
    }
}

fn single(token: Option<&Token>) -> Result<String, JqlError> {
    match token {
        Some(Token::Word(value) | Token::Quoted(value)) => Ok(value.clone()),
        _ => Err(invalid("Expected a value.")),
    }
}

fn parse_list(tokens: &[Token]) -> Result<(Vec<String>, usize), JqlError> {
    if tokens.first() != Some(&Token::Op("(")) {
        return Err(invalid("Expected '('."));
    }
    let mut values = Vec::new();
    let mut at = 1;
    loop {
        values.push(single(tokens.get(at))?);
        at += 1;
        match tokens.get(at) {
            Some(Token::Op(",")) => at += 1,
            Some(Token::Op(")")) => return Ok((values, at + 1)),
            _ => return Err(invalid("Expected ',' or ')'.")),
        }
    }
}

fn takes(field: Field, cmp: Cmp) -> bool {
    let listed = matches!(cmp, Cmp::Eq | Cmp::Ne | Cmp::In | Cmp::NotIn);
    match field {
        Field::Updated => matches!(cmp, Cmp::Ge | Cmp::Gt | Cmp::Le | Cmp::Lt),
        Field::Text => cmp == Cmp::Contains,
        Field::Key => matches!(cmp, Cmp::Eq | Cmp::In),
        Field::Assignee | Field::Priority | Field::Labels => {
            listed || matches!(cmp, Cmp::Is | Cmp::IsNot)
        }
        Field::Parent => listed || matches!(cmp, Cmp::Is | Cmp::IsNot),
        Field::Project
        | Field::IssueType
        | Field::StatusCategory
        | Field::Status
        | Field::Sprint => listed,
    }
}

fn check(field: Field, name: &str, cmp: Cmp, values: &[String]) -> Result<Option<i64>, JqlError> {
    if !takes(field, cmp) {
        return Err(invalid(format!(
            "The operator is not supported by the field '{name}'."
        )));
    }
    if matches!(cmp, Cmp::Is | Cmp::IsNot)
        && !values
            .iter()
            .all(|v| v.eq_ignore_ascii_case("empty") || v.eq_ignore_ascii_case("null"))
    {
        return Err(invalid(format!(
            "The operator 'is' takes only EMPTY on the field '{name}'."
        )));
    }
    if field == Field::Updated {
        return duration(&values[0]).map(Some);
    }
    Ok(None)
}

fn duration(text: &str) -> Result<i64, JqlError> {
    let body = text.strip_prefix('-').unwrap_or(text);
    let unit = body.chars().last().unwrap_or(' ');
    let size = match unit {
        'm' => 60,
        'h' => 3_600,
        'd' => 86_400,
        'w' => 604_800,
        _ => return Err(invalid(format!("The date '{text}' is invalid."))),
    };
    body[..body.len() - 1]
        .parse::<i64>()
        .map(|count| count * size)
        .map_err(|_| invalid(format!("The date '{text}' is invalid.")))
}

fn parse_order(tokens: &[Token]) -> Result<Vec<Order>, JqlError> {
    let mut order = Vec::new();
    let mut at = 0;
    loop {
        let Some(Token::Word(name)) = tokens.get(at) else {
            return Err(invalid("Expected a field to order by."));
        };
        let field = match name.to_ascii_lowercase().as_str() {
            "priority" => OrderField::Priority,
            "updated" => OrderField::Updated,
            "created" => OrderField::Created,
            "rank" => OrderField::Rank,
            "status" => OrderField::Status,
            "key" => OrderField::Key,
            _ => {
                return Err(invalid(format!(
                    "Field '{name}' does not exist or you do not have permission to view it."
                )));
            }
        };
        at += 1;
        let descending = match tokens.get(at) {
            Some(token) if is_word(token, "desc") => {
                at += 1;
                true
            }
            Some(token) if is_word(token, "asc") => {
                at += 1;
                false
            }
            _ => false,
        };
        order.push(Order { field, descending });
        match tokens.get(at) {
            None => return Ok(order),
            Some(Token::Op(",")) => at += 1,
            Some(_) => return Err(invalid("Expected ',' between the order fields.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(text: &str) -> String {
        match parse(text).unwrap_err() {
            JqlError::Invalid(message) => message,
            other => panic!("{text} gave {other:?}"),
        }
    }

    #[test]
    fn standard_issue_types_stand_for_the_three_working_types() {
        let filter = only_filter("issuetype in standardIssueTypes()");
        assert_eq!(filter.field, Field::IssueType);
        assert_eq!(filter.cmp, Cmp::In);
        assert_eq!(filter.values, ["Bug", "Story", "Task"]);
    }

    fn only_filter(text: &str) -> Filter {
        let query = parse(text).unwrap();
        assert_eq!(query.filters.len(), 1, "{text}");
        query.filters[0].clone()
    }

    #[test]
    fn a_field_jira_knows_and_the_fake_lacks_is_refused_by_its_name() {
        for name in OUTSIDE {
            let text = format!("project = CASE AND {name} = x");
            assert_eq!(
                parse(&text),
                Err(JqlError::Outside(name.to_owned())),
                "{text}"
            );
        }
        assert_eq!(
            parse("project = CASE AND Summary ~ export"),
            Err(JqlError::Outside("Summary".to_owned()))
        );
    }

    #[test]
    fn an_unknown_field_keeps_the_missing_field_message() {
        assert_eq!(
            refusal("project = CASE AND colour = red"),
            "Error in the JQL Query: Field 'colour' does not exist or you do not have permission to view it."
        );
    }

    #[test]
    fn a_text_with_one_double_quote_parses_to_its_value() {
        assert_eq!(
            only_filter("text ~ \"export \\\"timeout\"").values,
            ["export \"timeout"]
        );
        assert!(parse("project = CASE AND text ~ \"export timeout\"").is_ok());
        assert!(parse("project = CASE AND text ~ \"export \\\"a\\\" timeout\"").is_ok());
    }

    #[test]
    fn text_takes_the_contains_operator_and_nothing_else_takes_it() {
        let filter = only_filter("text ~ \"export timeout\"");
        assert_eq!(
            (filter.field, filter.cmp, filter.values),
            (
                Field::Text,
                Cmp::Contains,
                vec!["export timeout".to_owned()]
            )
        );
        for text in [
            "text = export",
            "text in (export)",
            "labels ~ export",
            "key ~ CASE-1",
            "assignee ~ ana",
        ] {
            assert!(
                refusal(text).contains("The operator is not supported by the field"),
                "{text}"
            );
        }
    }

    #[test]
    fn key_takes_equality_and_a_list_and_refuses_the_negative_operators() {
        assert_eq!(only_filter("key = CASE-1").cmp, Cmp::Eq);
        assert_eq!(
            only_filter("key in (CASE-1, CASE-2)").values,
            ["CASE-1", "CASE-2"]
        );
        for text in ["key != CASE-1", "key not in (CASE-1)", "key > CASE-1"] {
            assert!(
                refusal(text).contains("The operator is not supported by the field 'key'"),
                "{text}"
            );
        }
    }

    #[test]
    fn assignee_priority_and_sprint_read_their_values() {
        let query =
            parse("project = CASE AND assignee = abc-1 AND priority in (High, 1) AND sprint = 14")
                .unwrap();
        let read: Vec<(Field, Cmp, Vec<String>)> = query
            .filters
            .into_iter()
            .map(|f| (f.field, f.cmp, f.values))
            .collect();
        assert_eq!(
            read,
            [
                (Field::Project, Cmp::Eq, vec!["CASE".to_owned()]),
                (Field::Assignee, Cmp::Eq, vec!["abc-1".to_owned()]),
                (
                    Field::Priority,
                    Cmp::In,
                    vec!["High".to_owned(), "1".to_owned()]
                ),
                (Field::Sprint, Cmp::Eq, vec!["14".to_owned()]),
            ]
        );
    }

    #[test]
    fn is_empty_reads_on_assignee_priority_and_labels_alone() {
        assert_eq!(only_filter("assignee is EMPTY").cmp, Cmp::Is);
        assert_eq!(only_filter("priority is not empty").cmp, Cmp::IsNot);
        assert_eq!(only_filter("labels IS null").cmp, Cmp::Is);
        assert!(refusal("sprint is EMPTY").contains("not supported by the field 'sprint'"));
        assert_eq!(only_filter("parent is EMPTY").cmp, Cmp::Is);
        assert_eq!(only_filter("parent is not EMPTY").cmp, Cmp::IsNot);
        assert!(refusal("assignee is ana").contains("takes only EMPTY"));
    }

    #[test]
    fn a_backslash_escapes_a_quote_and_itself_inside_a_quoted_value() {
        assert_eq!(
            only_filter(r#"text ~ "export \"timeout\"""#).values,
            [r#"export "timeout""#]
        );
        assert_eq!(only_filter(r#"labels = "a\\b""#).values, [r"a\b"]);
        assert_eq!(only_filter(r"labels = 'it\'s'").values, ["it's"]);
        assert_eq!(only_filter(r#"labels = "a\nb""#).values, [r"a\nb"]);
        assert_eq!(
            refusal(r#"text ~ "export \""#),
            "Error in the JQL Query: The quoted string is not terminated."
        );
    }

    #[test]
    fn the_order_fields_stay_as_they_were() {
        let query = parse("project = CASE ORDER BY priority DESC, updated DESC").unwrap();
        assert_eq!(
            query.order,
            [
                Order {
                    field: OrderField::Priority,
                    descending: true
                },
                Order {
                    field: OrderField::Updated,
                    descending: true
                },
            ]
        );
        assert!(
            refusal("project = CASE ORDER BY summary ASC")
                .contains("Field 'summary' does not exist")
        );
    }

    fn groups(text: &str) -> Vec<Vec<(Field, Cmp)>> {
        parse(text)
            .unwrap()
            .either
            .into_iter()
            .map(|group| {
                group
                    .into_iter()
                    .flatten()
                    .map(|f| (f.field, f.cmp))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn an_or_between_clauses_of_one_field_in_parentheses_is_one_group() {
        assert_eq!(
            groups("project = CASE AND (parent in (A-1) OR parent is EMPTY)"),
            [[(Field::Parent, Cmp::In), (Field::Parent, Cmp::Is)]]
        );
        assert_eq!(
            groups("(labels in (\"a\") OR labels is EMPTY) AND priority in (High)"),
            [[(Field::Labels, Cmp::In), (Field::Labels, Cmp::Is)]]
        );
        let query = parse("project = CASE AND (assignee in (\"x\") OR assignee is EMPTY)").unwrap();
        assert_eq!(query.filters.len(), 1);
    }

    #[test]
    fn an_or_anywhere_else_is_refused_with_the_one_field_message() {
        for text in [
            "(parent in (A-1) OR labels is EMPTY)",
            "parent is EMPTY OR labels is EMPTY",
            "(parent = A-1 AND status = x OR parent is EMPTY)",
            "(parent in (A-1) OR (parent is EMPTY))",
        ] {
            assert_eq!(
                refusal(&format!("project = CASE AND {text}")),
                "Error in the JQL Query: The fake Jira takes OR only between clauses of one field.",
                "{text}"
            );
        }
    }

    fn shape(text: &str) -> Vec<Vec<usize>> {
        parse(text)
            .unwrap()
            .either
            .iter()
            .map(|group| group.iter().map(Vec::len).collect())
            .collect()
    }

    #[test]
    fn a_part_of_an_or_may_be_a_conjunction_with_or_without_its_own_parentheses() {
        let bare = "project = CASE AND (labels = \"a\" AND labels = \"b\" OR labels is EMPTY)";
        let wrapped = "project = CASE AND ((labels = \"a\" AND labels = \"b\") OR labels is EMPTY)";

        assert_eq!(shape(bare), [[2, 1]]);
        assert_eq!(shape(wrapped), [[2, 1]]);
        assert_eq!(parse(bare), parse(wrapped));
        assert_eq!(parse(bare).unwrap().filters.len(), 1);
        assert_eq!(
            groups(bare),
            [[
                (Field::Labels, Cmp::Eq),
                (Field::Labels, Cmp::Eq),
                (Field::Labels, Cmp::Is)
            ]]
        );
    }

    #[test]
    fn a_wrapped_conjunction_may_stand_on_either_side_of_the_or() {
        assert_eq!(
            shape("((labels = \"a\" AND labels = \"b\") OR (labels = \"c\" AND labels = \"d\"))"),
            [[2, 2]]
        );
        assert_eq!(
            shape("(labels is EMPTY OR (labels = \"a\" AND labels = \"b\"))"),
            [[1, 2]]
        );
    }

    #[test]
    fn a_part_that_mixes_fields_or_holds_an_or_of_its_own_is_refused_with_the_one_field_message() {
        let message =
            "Error in the JQL Query: The fake Jira takes OR only between clauses of one field.";
        for text in [
            "(labels = \"a\" OR assignee is EMPTY)",
            "(labels = \"a\" AND assignee is EMPTY OR labels is EMPTY)",
            "((labels = \"a\" OR labels = \"b\") OR labels is EMPTY)",
            "(labels = \"a\" AND (labels = \"b\" OR labels = \"c\") OR labels is EMPTY)",
            "((labels = \"a\" AND labels = \"b\") AND labels = \"c\" OR labels is EMPTY)",
            "((labels = \"a\" AND labels = \"b\") OR labels is EMPTY) OR labels = \"c\"",
        ] {
            assert_eq!(
                refusal(&format!("project = CASE AND {text}")),
                message,
                "{text}"
            );
        }
    }

    #[test]
    fn a_parenthesised_part_of_one_leaf_stays_refused() {
        assert_eq!(
            refusal("project = CASE AND (labels = \"a\" OR (labels is EMPTY))"),
            "Error in the JQL Query: The fake Jira takes OR only between clauses of one field."
        );
    }

    #[test]
    fn a_key_and_a_text_may_share_one_group_and_no_other_pair_may() {
        assert_eq!(
            groups("project = CASE AND (key = CASE-812 OR text ~ \"CASE\\\\-812*\")"),
            [[(Field::Key, Cmp::Eq), (Field::Text, Cmp::Contains)]]
        );
        for text in [
            "(key = CASE-812 OR assignee in (\"x\"))",
            "(text ~ \"a\" OR labels in (\"x\"))",
        ] {
            assert_eq!(
                refusal(&format!("project = CASE AND {text}")),
                "Error in the JQL Query: The fake Jira takes OR only between clauses of one field.",
                "{text}"
            );
        }
    }

    #[test]
    fn an_escaped_operator_and_a_trailing_star_reach_the_text_value() {
        assert_eq!(only_filter(r#"text ~ "a\\(b*""#).values, [r"a\(b*"]);
    }

    #[test]
    fn a_group_joined_by_and_still_flattens() {
        let query = parse("(project = CASE1) AND status in (1) ORDER BY Rank ASC").unwrap();
        assert_eq!(query.filters.len(), 2);
        assert_eq!(query.either.len(), 0);
    }
}
