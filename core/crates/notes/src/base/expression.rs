//! The language of filters and formulas, read into a tree. Its operators bind
//! as JavaScript's do.

use super::value::Value;

/// A filter is a line; one longer isn't read.
const LONGEST: usize = 20_000;
/// Deeper would end the stack.
const DEEPEST: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    Value(Value),
    Name(String),
    Member(Box<Expression>, String),
    Index(Box<Expression>, Box<Expression>),
    Call(Box<Expression>, Vec<Expression>),
    Not(Box<Expression>),
    Minus(Box<Expression>),
    Binary(Operator, Box<Expression>, Box<Expression>),
    List(Vec<Expression>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

impl Operator {
    fn of(sign: &str) -> Option<Self> {
        Some(match sign {
            "||" => Self::Or,
            "&&" => Self::And,
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            "<" => Self::Less,
            "<=" => Self::LessOrEqual,
            ">" => Self::Greater,
            ">=" => Self::GreaterOrEqual,
            "+" => Self::Add,
            "-" => Self::Subtract,
            "*" => Self::Multiply,
            "/" => Self::Divide,
            "%" => Self::Remainder,
            _ => return None,
        })
    }

    /// The higher binds first.
    fn strength(self) -> usize {
        match self {
            Self::Or => 1,
            Self::And => 2,
            Self::Equal | Self::NotEqual => 3,
            Self::Less | Self::LessOrEqual | Self::Greater | Self::GreaterOrEqual => 4,
            Self::Add | Self::Subtract => 5,
            Self::Multiply | Self::Divide | Self::Remainder => 6,
        }
    }
}

impl Expression {
    /// The error is for a person.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > LONGEST {
            return Err("The expression is too long.".to_owned());
        }
        let tokens = tokens(text)?;
        if tokens.is_empty() {
            return Err("The expression is empty.".to_owned());
        }
        let mut reader = Reader { tokens: tokens.into_iter().peekable(), depth: 0 };
        let expression = reader.expression(0)?;
        match reader.tokens.next() {
            Some(extra) => Err(format!("“{extra}” isn't understood here.")),
            None => Ok(expression),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Value(Value),
    Name(String),
    Sign(&'static str),
}

impl std::fmt::Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Value(value) => f.write_str(&value.shown()),
            Self::Name(name) => f.write_str(name),
            Self::Sign(sign) => f.write_str(sign),
        }
    }
}

/// The longer before those they begin with.
const SIGNS: &[&str] = &[
    "==", "!=", "<=", ">=", "&&", "||", "+", "-", "*", "/", "%", "<", ">", "!", "(", ")", "[", "]",
    ",", ".",
];

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let length =
            |is_in: &dyn Fn(char) -> bool| rest.find(|char| !is_in(char)).unwrap_or(rest.len());
        let is_number = |text: &str| text.starts_with(|char: char| char.is_ascii_digit());
        // A `/` divides what is before it; where nothing is, it opens a pattern.
        let is_value_next = match tokens.last() {
            None => true,
            Some(Token::Sign(sign)) => !matches!(*sign, ")" | "]"),
            Some(_) => false,
        };
        let end = if first.is_whitespace() {
            first.len_utf8()
        } else if first == '"' || first == '\'' {
            let (text, end) = quoted(rest, first).ok_or("A quoted text isn't closed.")?;
            tokens.push(Token::Value(Value::Text(text)));
            end
        } else if is_number(rest) || (is_value_next && first == '.' && is_number(&rest[1..])) {
            let end = length(&|char| char.is_ascii_digit() || char == '.');
            let number = rest[..end].parse();
            let number = number.map_err(|_| format!("“{}” isn't a number.", &rest[..end]))?;
            tokens.push(Token::Value(Value::Number(number)));
            end
        } else if first.is_alphabetic() || first == '_' || first == '$' {
            let end = length(&|char| char.is_alphanumeric() || char == '_' || char == '$');
            tokens.push(Token::Name(rest[..end].to_owned()));
            end
        } else if first == '/' && is_value_next {
            let end = pattern_end(rest).ok_or("A regular expression isn't closed.")?;
            let after = &rest[end + 1..];
            let flags = after.find(|char: char| !char.is_alphabetic()).unwrap_or(after.len());
            let pattern = rest[1..end].to_owned();
            tokens.push(Token::Value(Value::Regex { pattern, flags: after[..flags].to_owned() }));
            end + 1 + flags
        } else if let Some(sign) = SIGNS.iter().find(|sign| rest.starts_with(**sign)) {
            tokens.push(Token::Sign(sign));
            sign.len()
        } else {
            return Err(format!("“{first}” isn't understood here."));
        };
        rest = &rest[end..];
    }
    Ok(tokens)
}

fn quoted(text: &str, quote: char) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut signs = text.char_indices().skip(1);
    while let Some((at, sign)) = signs.next() {
        out.push(match sign {
            _ if sign == quote => return Some((out, at + 1)),
            '\\' => match signs.next()?.1 {
                'n' => '\n',
                't' => '\t',
                other => other,
            },
            _ => sign,
        });
    }
    None
}

/// Where the `/` is that closes the pattern `text` begins with.
fn pattern_end(text: &str) -> Option<usize> {
    let mut is_class = false;
    let mut signs = text.char_indices().skip(1);
    while let Some((at, sign)) = signs.next() {
        match sign {
            '\\' => drop(signs.next()),
            '[' => is_class = true,
            ']' => is_class = false,
            '/' if !is_class => return Some(at),
            _ => {}
        }
    }
    None
}

struct Reader {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    depth: usize,
}

impl Reader {
    fn takes(&mut self, sign: &str) -> bool {
        self.tokens.next_if(|next| matches!(next, Token::Sign(it) if *it == sign)).is_some()
    }

    fn deeper<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.depth == DEEPEST {
            return Err("The expression nests too deep.".to_owned());
        }
        self.depth += 1;
        let done = read(self);
        self.depth -= 1;
        done
    }

    fn operator(&mut self) -> Option<Operator> {
        if let Some(Token::Sign(sign)) = self.tokens.peek() { Operator::of(sign) } else { None }
    }

    /// Up to an operator that binds no stronger than `least`.
    fn expression(&mut self, least: usize) -> Result<Expression, String> {
        self.deeper(|reader| {
            let mut left = reader.unary()?;
            while let Some(operator) = reader.operator().filter(|it| it.strength() > least) {
                reader.tokens.next();
                let right = reader.expression(operator.strength())?;
                left = Expression::Binary(operator, Box::new(left), Box::new(right));
            }
            Ok(left)
        })
    }

    fn unary(&mut self) -> Result<Expression, String> {
        if self.takes("!") {
            return Ok(Expression::Not(Box::new(self.deeper(Self::unary)?)));
        }
        if self.takes("-") {
            return Ok(Expression::Minus(Box::new(self.deeper(Self::unary)?)));
        }
        let first = self.first()?;
        self.after(first)
    }

    fn first(&mut self) -> Result<Expression, String> {
        match self.tokens.next().ok_or("The expression ends too soon.")? {
            Token::Value(value) => Ok(Expression::Value(value)),
            Token::Name(name) => Ok(match &*name {
                "true" => Expression::Value(Value::Bool(true)),
                "false" => Expression::Value(Value::Bool(false)),
                "null" => Expression::Value(Value::Null),
                _ => Expression::Name(name),
            }),
            Token::Sign("(") => {
                let inner = self.expression(0)?;
                self.takes(")").then_some(inner).ok_or("A parenthesis isn't closed.".to_owned())
            }
            Token::Sign("[") => Ok(Expression::List(self.items("]", "A list isn't closed.")?)),
            other => Err(format!("“{other}” isn't understood here.")),
        }
    }

    fn items(&mut self, close: &str, unclosed: &str) -> Result<Vec<Expression>, String> {
        let mut items = Vec::new();
        if self.takes(close) {
            return Ok(items);
        }
        loop {
            items.push(self.expression(0)?);
            if !self.takes(",") {
                break;
            }
        }
        self.takes(close).then_some(items).ok_or(unclosed.to_owned())
    }

    /// The members, places and calls that follow a value.
    fn after(&mut self, mut it: Expression) -> Result<Expression, String> {
        let depth = self.depth;
        loop {
            // Each is a level of the tree, however flat it is written.
            self.depth += 1;
            if self.depth > DEEPEST {
                return Err("The expression nests too deep.".to_owned());
            }
            if self.takes(".") {
                let Some(Token::Name(name)) = self.tokens.next() else {
                    return Err("A “.” is followed by a name.".to_owned());
                };
                it = Expression::Member(Box::new(it), name);
            } else if self.takes("[") {
                let place = self.expression(0)?;
                if !self.takes("]") {
                    return Err("A “[” isn't closed.".to_owned());
                }
                it = Expression::Index(Box::new(it), Box::new(place));
            } else if self.takes("(") {
                it = Expression::Call(
                    Box::new(it),
                    self.items(")", "A call's parenthesis isn't closed.")?,
                );
            } else {
                self.depth = depth;
                return Ok(it);
            }
        }
    }
}
