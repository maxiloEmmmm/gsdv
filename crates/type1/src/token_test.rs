use super::*;

/// All tokens of `text`.
/// Example: `all(b"1 2")` -> `[Int(1), Int(2)]`.
fn all(text: &[u8]) -> Vec<Token<'_>> {
    let mut lx = Lexer::new(text);
    let mut out = Vec::new();
    while let Some(t) = lx.token().unwrap() {
        out.push(t);
    }
    out
}

#[test]
fn numbers_follow_plrm_syntax() {
    assert_eq!(
        all(b"-12 +7 8#377 16#ff 0.001 -.5 1e3 99999999999999999999"),
        [
            Token::Int(-12),
            Token::Int(7),
            Token::Int(255),
            Token::Int(255),
            Token::Real(0.001),
            Token::Real(-0.5),
            Token::Real(1000.0),
            Token::Real(1e20)
        ]
    );
}

#[test]
fn names_strings_and_delimiters() {
    assert_eq!(
        all(b"/a//b-| (x(y)\\)z)<4F>[]{}<<>> % comment\n-|"),
        [
            Token::Literal(b"a"),
            Token::Literal(b"b-|"),
            Token::Str(b"x(y)\\)z"),
            Token::HexStr(b"4F"),
            Token::ArrayOpen,
            Token::ArrayClose,
            Token::ProcOpen,
            Token::ProcClose,
            Token::DictOpen,
            Token::DictClose,
            Token::Name(b"-|"),
        ]
    );
}

#[test]
fn binary_starts_after_exactly_one_blank() {
    // §2.4: the bytes after `RD ` may themselves begin with white space.
    let mut lx = Lexer::new(b"3 RD  \r\nND");
    assert_eq!(lx.token().unwrap(), Some(Token::Int(3)));
    assert_eq!(lx.token().unwrap(), Some(Token::Name(b"RD")));
    assert_eq!(lx.binary(3).unwrap(), b" \r\n");
    assert_eq!(lx.token().unwrap(), Some(Token::Name(b"ND")));
    assert!(lx.binary(1).is_err());
}

#[test]
fn malformed_text_is_an_error() {
    assert!(Lexer::new(b"(open").token().is_err());
    assert!(Lexer::new(b"<4F").token().is_err());
    assert!(Lexer::new(b")").token().is_err());
}
