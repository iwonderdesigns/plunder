//! Parse operators before binding prompts, so a value containing "OR" or
//! parentheses cannot introduce another clause.
use chrono::NaiveDate;
use plunder_domain::Folder;
use plunder_mail::Message;
use regex::RegexBuilder;
use std::collections::BTreeMap;

pub type Params = BTreeMap<String, String>;
type Result<T> = std::result::Result<T, &'static str>;
const SYNTAX: &str = "invalid local query";
pub struct Row<'a> {
    pub message: &'a Message,
    pub document: &'a str,
    pub missing: bool,
}

pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Text(String, String),
    Pattern(regex::Regex),
    Date(bool, NaiveDate),
}

impl Expr {
    // Unknown body coverage stays unknown under negation.
    pub fn test(&self, row: &Row<'_>) -> Option<bool> {
        let m = row.message;
        let fields = [
            &m.subject[..],
            &m.sender,
            &m.address,
            &m.body,
            &m.attachment,
            &m.label,
            &m.account,
            row.document,
        ];
        let outgoing = matches!(m.origin.unwrap_or(m.folder), Folder::Drafts | Folder::Sent);
        match self {
            Self::And(children) | Self::Or(children) => {
                let any = matches!(self, Self::Or(_));
                let mut result = Some(!any);
                for child in children {
                    match child.test(row) {
                        Some(b) if b == any => return Some(any),
                        None => result = None,
                        _ => (),
                    }
                }
                result
            }
            Self::Not(expr) => expr.test(row).map(|v| !v),
            Self::Date(before, date) => NaiveDate::parse_from_str(&m.date, "%a, %b %e, %Y")
                .ok()
                .map(|d| if *before { d < *date } else { d >= *date }),
            Self::Pattern(re) => {
                if fields.iter().any(|s| re.is_match(s)) {
                    Some(true)
                } else {
                    (!row.missing).then_some(false)
                }
            }
            Self::Text(field, term) => {
                let has = |s: &str| s.to_lowercase().contains(term);
                Some(match field.as_str() {
                    "from" => !outgoing && (has(&m.sender) || has(&m.address)),
                    "to" => outgoing && has(&m.address),
                    "subject" => has(&m.subject),
                    "account" => {
                        m.key.account_id.as_str() == term || m.account.to_lowercase() == *term
                    }
                    "thread" => m.thread.to_lowercase() == *term,
                    "category" => m.category.to_lowercase() == *term,
                    "label" => m.label.to_lowercase() == *term,
                    "in" => format!("{:?}", m.folder).eq_ignore_ascii_case(term),
                    "filename" => has(&m.attachment),
                    "has" => !m.attachment.is_empty(),
                    "is" => match term.as_str() {
                        "snoozed" => m.snooze_until.is_some(),
                        "unread" => m.unread,
                        "read" => !m.unread,
                        _ => m.starred,
                    },
                    "body" => {
                        if row.missing && m.body.is_empty() {
                            return None;
                        } else {
                            has(&m.body)
                        }
                    }
                    _ => {
                        if fields.into_iter().any(has) {
                            true
                        } else if row.missing {
                            return None;
                        } else {
                            false
                        }
                    }
                })
            }
        }
    }
}

struct Parser<'a> {
    words: Vec<String>,
    i: usize,
    params: Option<&'a Params>,
    used: Vec<String>,
    today: NaiveDate,
}
impl Parser<'_> {
    fn take(&mut self, s: &str) -> bool {
        if self.words.get(self.i).is_some_and(|w| w == s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn group(&mut self, depth: usize) -> Result<Expr> {
        if depth > 16 {
            return Err(SYNTAX);
        }
        let mut or = vec![];
        loop {
            let mut and = vec![];
            loop {
                let negate = self.take("NOT") || self.take("-");
                let expr = if self.take("(") {
                    let group = self.group(depth + 1)?;
                    if !self.take(")") {
                        return Err(SYNTAX);
                    }
                    group
                } else {
                    let word = self.words.get(self.i).ok_or(SYNTAX)?.clone();
                    if matches!(word.as_str(), "AND" | "OR" | ")" | "NOT" | "-") {
                        return Err(SYNTAX);
                    }
                    self.i += 1;
                    self.term(&word)?
                };
                and.push(if negate {
                    Expr::Not(Box::new(expr))
                } else {
                    expr
                });
                if self.take("AND") {
                    continue;
                }
                if matches!(
                    self.words.get(self.i).map(String::as_str),
                    None | Some("OR" | ")")
                ) {
                    break;
                }
            }
            or.push(Expr::And(and));
            if !self.take("OR") {
                break;
            }
        }
        Ok(Expr::Or(or))
    }
    fn term(&mut self, word: &str) -> Result<Expr> {
        let (field, raw) = word
            .split_once(':')
            .filter(|(key, _)| {
                matches!(
                    *key,
                    "literal"
                        | "account"
                        | "from"
                        | "to"
                        | "thread"
                        | "category"
                        | "label"
                        | "in"
                        | "has"
                        | "is"
                        | "filename"
                        | "subject"
                        | "body"
                        | "after"
                        | "before"
                        | "regex"
                )
            })
            .unwrap_or(("", word));
        let value = if field != "literal"
            && let Some(name) = raw.strip_prefix('$')
        {
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return Err(SYNTAX);
            }
            self.used.push(name.to_owned());
            let Some(params) = self.params else {
                return Ok(Expr::Text(field.into(), String::new()));
            };
            params
                .get(name)
                .ok_or("missing smart folder parameter")?
                .as_str()
        } else {
            raw
        };
        if value.is_empty() || value.len() > 1024 {
            return Err(SYNTAX);
        }
        let term = value.to_lowercase();
        match field {
            "before" | "after" => {
                let date = match term.as_str() {
                    "today" => self.today,
                    "yesterday" => self.today.pred_opt().ok_or(SYNTAX)?,
                    _ => NaiveDate::parse_from_str(&term.replace('/', "-"), "%Y-%m-%d")
                        .map_err(|_| "expected YYYY-MM-DD")?,
                };
                Ok(Expr::Date(field == "before", date))
            }
            "regex" => RegexBuilder::new(value)
                .case_insensitive(true)
                .size_limit(65536)
                .dfa_size_limit(131072)
                .build()
                .map(Expr::Pattern)
                .map_err(|_| "invalid or oversized regular expression"),
            "is" if !matches!(term.as_str(), "unread" | "read" | "starred" | "snoozed") => {
                Err(SYNTAX)
            }
            "has" if term != "attachment" => Err(SYNTAX),
            _ => Ok(Expr::Text(field.to_string(), term)),
        }
    }
}

pub fn parse(input: &str, params: Option<&Params>, today: NaiveDate) -> Result<Expr> {
    if input.len() > 4096 || input.contains('\0') {
        return Err(SYNTAX);
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some('"') | Some('\\')) => {
                word.push(chars.next().unwrap())
            }
            '"' => {
                if !quoted && word.is_empty() {
                    word.push_str("literal:");
                }
                quoted = !quoted;
            }
            '-' if !quoted && word.is_empty() => words.push("-".into()),
            _ if !quoted && (c.is_whitespace() || matches!(c, '(' | ')')) => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                if !c.is_whitespace() {
                    words.push(c.to_string());
                }
            }
            _ => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    if quoted || words.len() > 128 {
        return Err(SYNTAX);
    }
    let mut parser = Parser {
        words,
        i: 0,
        params,
        used: vec![],
        today,
    };
    let expr = parser.group(0)?;
    if parser.i != parser.words.len()
        || params.is_some_and(|p| p.keys().any(|k| !parser.used.contains(k)))
    {
        return Err(SYNTAX);
    }
    Ok(expr)
}
