use crate::error::AppError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VdfValue {
    String(String),
    Object(Vec<(String, VdfValue)>),
}

impl VdfValue {
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            Self::Object(_) => None,
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&VdfValue> {
        let Self::Object(entries) = self else {
            return None;
        };

        entries
            .iter()
            .find(|(entry_key, _)| entry_key.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    pub(crate) fn entries(&self) -> Option<&[(String, VdfValue)]> {
        match self {
            Self::String(_) => None,
            Self::Object(entries) => Some(entries),
        }
    }
}

pub(crate) fn parse(input: &str) -> Result<VdfValue, AppError> {
    let tokens = tokenize(input)?;
    let mut parser = Parser {
        tokens,
        position: 0,
    };
    let root = parser.object(false)?;
    if parser.position != parser.tokens.len() {
        return Err(parse_error("Unexpected tokens after the VDF document."));
    }
    Ok(root)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    String(String),
    OpenBrace,
    CloseBrace,
}

struct Parser {
    tokens: Vec<Token>,
    position: usize,
}

impl Parser {
    fn object(&mut self, expect_closing_brace: bool) -> Result<VdfValue, AppError> {
        let mut entries = Vec::new();
        loop {
            match self.peek() {
                None if expect_closing_brace => {
                    return Err(parse_error("Unclosed object in VDF document."));
                }
                None => return Ok(VdfValue::Object(entries)),
                Some(Token::CloseBrace) if expect_closing_brace => {
                    self.position += 1;
                    return Ok(VdfValue::Object(entries));
                }
                Some(Token::CloseBrace) => {
                    return Err(parse_error("Unexpected closing brace in VDF document."));
                }
                Some(Token::OpenBrace) => {
                    return Err(parse_error("VDF object has no key."));
                }
                Some(Token::String(_)) => {}
            }

            let key = self.next_string()?;
            let value = match self.next() {
                Some(Token::String(value)) => VdfValue::String(value),
                Some(Token::OpenBrace) => self.object(true)?,
                Some(Token::CloseBrace) | None => {
                    return Err(parse_error("VDF key has no value."));
                }
            };
            entries.push((key, value));
        }
    }

    fn next_string(&mut self) -> Result<String, AppError> {
        match self.next() {
            Some(Token::String(value)) => Ok(value),
            _ => Err(parse_error("Expected a VDF string.")),
        }
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.position).cloned();
        self.position += usize::from(token.is_some());
        token
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }
}

fn tokenize(input: &str) -> Result<Vec<Token>, AppError> {
    let mut tokens = Vec::new();
    let characters: Vec<char> = input.chars().collect();
    let mut position = 0;

    while position < characters.len() {
        match characters[position] {
            character if character.is_whitespace() => position += 1,
            '/' if characters.get(position + 1) == Some(&'/') => {
                position += 2;
                while position < characters.len() && characters[position] != '\n' {
                    position += 1;
                }
            }
            '{' => {
                tokens.push(Token::OpenBrace);
                position += 1;
            }
            '}' => {
                tokens.push(Token::CloseBrace);
                position += 1;
            }
            '"' => {
                position += 1;
                let mut value = String::new();
                let mut closed = false;
                while position < characters.len() {
                    match characters[position] {
                        '"' => {
                            position += 1;
                            closed = true;
                            break;
                        }
                        '\\' => {
                            position += 1;
                            let escaped = characters
                                .get(position)
                                .ok_or_else(|| parse_error("Unclosed escape in VDF string."))?;
                            value.push(*escaped);
                            position += 1;
                        }
                        character => {
                            value.push(character);
                            position += 1;
                        }
                    }
                }
                if !closed {
                    return Err(parse_error("Unclosed quoted string in VDF document."));
                }
                tokens.push(Token::String(value));
            }
            _ => {
                let start = position;
                while position < characters.len()
                    && !characters[position].is_whitespace()
                    && !matches!(characters[position], '{' | '}')
                {
                    position += 1;
                }
                tokens.push(Token::String(characters[start..position].iter().collect()));
            }
        }
    }

    Ok(tokens)
}

fn parse_error(message: impl Into<String>) -> AppError {
    AppError::backend("invalid_steam_vdf", message, None)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_comments_escaped_windows_paths_and_nested_objects() {
        let value = parse(
            r#"// Steam permits comments
            "libraryfolders" { "1" "D:\\SteamLibrary" "2" { "path" "E:\\Steam" } }"#,
        )
        .unwrap();

        let libraries = value.get("libraryfolders").unwrap();
        assert_eq!(
            libraries.get("1").unwrap().as_str(),
            Some(r"D:\SteamLibrary")
        );
        assert_eq!(
            libraries.get("2").unwrap().get("path").unwrap().as_str(),
            Some(r"E:\Steam")
        );
    }
}
