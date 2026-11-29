#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Project,
    IssueType,
    StatusCategory,
    Status,
    Updated,
    Parent,
    Labels,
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
}

impl Cmp {
    #[must_use]
    pub fn is_negative(self) -> bool {
        matches!(self, Self::Ne | Self::NotIn)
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
    pub order: Vec<Order>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JqlError {
    Unbounded,
    Invalid(String),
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
            let mut end = at + 1;
            while end < chars.len() && chars[end] != c {
                end += 1;
            }
            if end >= chars.len() {
                return Err(invalid("The quoted string is not terminated."));
            }
            tokens.push(Token::Quoted(chars[at + 1..end].iter().collect()));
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

fn operator(c: char, next: Option<char>) -> Option<(&'static str, usize)> {
    match (c, next) {
        ('(', _) => Some(("(", 1)),
        (')', _) => Some((")", 1)),
        (',', _) => Some((",", 1)),
        ('=', _) => Some(("=", 1)),
        ('!', Some('=')) => Some(("!=", 2)),
        ('>', Some('=')) => Some((">=", 2)),
        ('>', _) => Some((">", 1)),
        ('<', Some('=')) => Some(("<=", 2)),
        ('<', _) => Some(("<", 1)),
        _ => None,
    }
}

fn is_boundary(c: char) -> bool {
    c.is_whitespace() || "(),=!<>\"'".contains(c)
}

fn is_word(token: &Token, expected: &str) -> bool {
    matches!(token, Token::Word(word) if word.eq_ignore_ascii_case(expected))
}

pub fn parse(text: &str) -> Result<Query, JqlError> {
    let tokens = tokenize(text)?;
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
    let filters = parse_filters(clauses)?;
    let order = if split.is_some() {
        parse_order(ordering)?
    } else {
        Vec::new()
    };
    Ok(Query { filters, order })
}

fn parse_filters(tokens: &[Token]) -> Result<Vec<Filter>, JqlError> {
    let mut filters = Vec::new();
    let mut at = 0;
    loop {
        if tokens.get(at) == Some(&Token::Op("(")) {
            let end = closing(tokens, at)?;
            filters.extend(parse_filters(&tokens[at + 1..end])?);
            at = end + 1;
        } else {
            let (filter, used) = parse_filter(&tokens[at..])?;
            filters.push(filter);
            at += used;
        }
        match tokens.get(at) {
            None => return Ok(filters),
            Some(token) if is_word(token, "and") => at += 1,
            Some(_) => return Err(invalid("Expected 'AND' or 'ORDER BY'.")),
        }
    }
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

fn field_named(name: &str) -> Result<Field, JqlError> {
    match name.to_ascii_lowercase().as_str() {
        "project" => Ok(Field::Project),
        "issuetype" | "type" => Ok(Field::IssueType),
        "statuscategory" => Ok(Field::StatusCategory),
        "status" => Ok(Field::Status),
        "updated" => Ok(Field::Updated),
        "parent" => Ok(Field::Parent),
        "labels" | "label" => Ok(Field::Labels),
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

fn check(field: Field, name: &str, cmp: Cmp, values: &[String]) -> Result<Option<i64>, JqlError> {
    let ordered = matches!(cmp, Cmp::Ge | Cmp::Gt | Cmp::Le | Cmp::Lt);
    if (field == Field::Updated) != ordered {
        return Err(invalid(format!(
            "The operator is not supported by the field '{name}'."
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
