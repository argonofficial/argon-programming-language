use argon::errors::ErrorKind;
use argon::lexer::{tokenize, TokenKind};

fn kinds(source: &str) -> Vec<TokenKind> {
    tokenize(source)
        .expect("lexing should succeed")
        .into_iter()
        .map(|t| t.kind)
        .collect()
}

#[test]
fn lexes_keywords_and_identifiers() {
    assert_eq!(
        kinds("let if else while break continue true false outln name_1"),
        vec![
            TokenKind::Let,
            TokenKind::If,
            TokenKind::Else,
            TokenKind::While,
            TokenKind::Break,
            TokenKind::Continue,
            TokenKind::True,
            TokenKind::False,
            TokenKind::Outln,
            TokenKind::Ident("name_1".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_numbers_and_strings() {
    assert_eq!(
        kinds(r#"42 36.5 "Argon" 0"#),
        vec![
            TokenKind::Int(42),
            TokenKind::Float(36.5),
            TokenKind::Str("Argon".into()),
            TokenKind::Int(0),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_string_escapes() {
    assert_eq!(
        kinds(r#""a\nb\t\"q\"\\""#),
        vec![TokenKind::Str("a\nb\t\"q\"\\".into()), TokenKind::Eof]
    );
}

#[test]
fn lexes_all_operators() {
    assert_eq!(
        kinds("+ - * / % == != > < >= <= && || ! = : , ( ) { }"),
        vec![
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::Star,
            TokenKind::Slash,
            TokenKind::Percent,
            TokenKind::EqEq,
            TokenKind::BangEq,
            TokenKind::Greater,
            TokenKind::Less,
            TokenKind::GreaterEq,
            TokenKind::LessEq,
            TokenKind::AndAnd,
            TokenKind::OrOr,
            TokenKind::Bang,
            TokenKind::Assign,
            TokenKind::Colon,
            TokenKind::Comma,
            TokenKind::LParen,
            TokenKind::RParen,
            TokenKind::LBrace,
            TokenKind::RBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn skips_comments_and_tracks_positions() {
    let tokens = tokenize("// comment\nlet x = 1 // trailing\n  outln(x)").unwrap();
    let let_token = &tokens[0];
    assert_eq!((let_token.pos.line, let_token.pos.column), (2, 1));
    let outln = tokens.iter().find(|t| t.kind == TokenKind::Outln).unwrap();
    assert_eq!((outln.pos.line, outln.pos.column), (3, 3));
}

#[test]
fn rejects_invalid_character() {
    let err = tokenize("let x = 1 @").unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidToken);
    assert_eq!((err.line, err.column), (Some(1), Some(11)));
    assert!(err.message.contains('@'));
}

#[test]
fn rejects_unterminated_string() {
    let err = tokenize("outln(\"oops)").unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidToken);
    assert!(err.message.contains("unterminated"));
    assert_eq!(err.line, Some(1));
}

#[test]
fn rejects_invalid_escape() {
    let err = tokenize(r#""bad \q""#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidToken);
    assert!(err.message.contains("escape"));
}

#[test]
fn rejects_lone_ampersand_but_lexes_pipe() {
    assert_eq!(tokenize("a & b").unwrap_err().kind, ErrorKind::InvalidToken);
    // A lone `|` is a token (it separates `switch` alternatives); the parser rejects it elsewhere.
    assert!(tokenize("a | b").is_ok());
}

#[test]
fn rejects_out_of_range_integer() {
    let err = tokenize("99999999999999999999").unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidToken);
    assert!(err.message.contains("out of range"));
}

#[test]
fn rejects_malformed_number() {
    assert_eq!(tokenize("12abc").unwrap_err().kind, ErrorKind::InvalidToken);
}

// ------------------------------------------------- comments, null, out/in

#[test]
fn comments_are_ignored() {
    assert_eq!(kinds("// only a comment"), vec![TokenKind::Eof]);
    assert_eq!(kinds("// c\n// d\n"), vec![TokenKind::Eof]);
    assert_eq!(
        kinds("let age = 14 // This is also a comment"),
        vec![
            TokenKind::Let,
            TokenKind::Ident("age".into()),
            TokenKind::Assign,
            TokenKind::Int(14),
            TokenKind::Eof,
        ]
    );
    assert_eq!(kinds("/// triple slash\n1"), vec![TokenKind::Int(1), TokenKind::Eof]);
    assert_eq!(
        kinds("// quotes \" and braces { ( inside\n1"),
        vec![TokenKind::Int(1), TokenKind::Eof]
    );
}

#[test]
fn double_slash_inside_strings_is_not_a_comment() {
    assert_eq!(
        kinds(r#"outln("https://example.com")"#),
        vec![
            TokenKind::Outln,
            TokenKind::LParen,
            TokenKind::Str("https://example.com".into()),
            TokenKind::RParen,
            TokenKind::Eof,
        ]
    );
    assert_eq!(
        kinds("\"a // b\" // real comment"),
        vec![TokenKind::Str("a // b".into()), TokenKind::Eof]
    );
}

#[test]
fn single_slash_is_still_division() {
    assert_eq!(
        kinds("10 / 2 // half"),
        vec![TokenKind::Int(10), TokenKind::Slash, TokenKind::Int(2), TokenKind::Eof]
    );
}

#[test]
fn positions_are_correct_after_comments() {
    let tokens = tokenize("// first\nlet x // second\nout").unwrap();
    assert_eq!((tokens[0].pos.line, tokens[0].pos.column), (2, 1));
    assert_eq!(tokens[2].kind, TokenKind::Out);
    assert_eq!((tokens[2].pos.line, tokens[2].pos.column), (3, 1));
}

#[test]
fn lexes_out_in_null_and_question_mark() {
    assert_eq!(
        kinds("out in null Int?"),
        vec![
            TokenKind::Out,
            TokenKind::In,
            TokenKind::Null,
            TokenKind::Ident("Int".into()),
            TokenKind::Question,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn keyword_prefixes_stay_identifiers() {
    assert_eq!(
        kinds("input output nullable inner"),
        vec![
            TokenKind::Ident("input".into()),
            TokenKind::Ident("output".into()),
            TokenKind::Ident("nullable".into()),
            TokenKind::Ident("inner".into()),
            TokenKind::Eof,
        ]
    );
}

// ------------------------------------------------- arrays

#[test]
fn lexes_brackets_and_dot() {
    assert_eq!(
        kinds("[1, 2].length"),
        vec![
            TokenKind::LBracket,
            TokenKind::Int(1),
            TokenKind::Comma,
            TokenKind::Int(2),
            TokenKind::RBracket,
            TokenKind::Dot,
            TokenKind::Ident("length".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn dot_does_not_break_float_literals() {
    assert_eq!(kinds("1.5"), vec![TokenKind::Float(1.5), TokenKind::Eof]);
    assert_eq!(
        kinds("a[0].b"),
        vec![
            TokenKind::Ident("a".into()),
            TokenKind::LBracket,
            TokenKind::Int(0),
            TokenKind::RBracket,
            TokenKind::Dot,
            TokenKind::Ident("b".into()),
            TokenKind::Eof,
        ]
    );
    assert_eq!(
        kinds("Int[]"),
        vec![
            TokenKind::Ident("Int".into()),
            TokenKind::LBracket,
            TokenKind::RBracket,
            TokenKind::Eof
        ]
    );
}

// ------------------------------------------------- functions

#[test]
fn lexes_fn_return_and_arrow() {
    assert_eq!(
        kinds("fn add(a: Int) -> Int { return a }"),
        vec![
            TokenKind::Fn,
            TokenKind::Ident("add".into()),
            TokenKind::LParen,
            TokenKind::Ident("a".into()),
            TokenKind::Colon,
            TokenKind::Ident("Int".into()),
            TokenKind::RParen,
            TokenKind::Arrow,
            TokenKind::Ident("Int".into()),
            TokenKind::LBrace,
            TokenKind::Return,
            TokenKind::Ident("a".into()),
            TokenKind::RBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn arrow_does_not_disturb_minus_and_greater() {
    assert_eq!(
        kinds("a - b > c"),
        vec![
            TokenKind::Ident("a".into()),
            TokenKind::Minus,
            TokenKind::Ident("b".into()),
            TokenKind::Greater,
            TokenKind::Ident("c".into()),
            TokenKind::Eof,
        ]
    );
    assert_eq!(kinds("a - -b"), kinds("a - -b"));
    assert_eq!(
        kinds("1->2"),
        vec![TokenKind::Int(1), TokenKind::Arrow, TokenKind::Int(2), TokenKind::Eof]
    );
    assert_eq!(kinds("x >= -1")[1], TokenKind::GreaterEq);
}

#[test]
fn function_keyword_prefixes_stay_identifiers() {
    assert_eq!(
        kinds("fnord returned function"),
        vec![
            TokenKind::Ident("fnord".into()),
            TokenKind::Ident("returned".into()),
            TokenKind::Ident("function".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn fat_arrow_is_not_greater_equal() {
    assert_eq!(
        kinds("=> >= = > == |"),
        vec![
            TokenKind::FatArrow,
            TokenKind::GreaterEq,
            TokenKind::Assign,
            TokenKind::Greater,
            TokenKind::EqEq,
            TokenKind::Pipe,
            TokenKind::Eof,
        ]
    );
    // Without spaces the longest operator still wins.
    assert_eq!(
        kinds("a>=b=>c"),
        vec![
            TokenKind::Ident("a".into()),
            TokenKind::GreaterEq,
            TokenKind::Ident("b".into()),
            TokenKind::FatArrow,
            TokenKind::Ident("c".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn switch_is_a_keyword_but_case_and_default_are_not() {
    assert_eq!(kinds("switch")[0], TokenKind::Switch);
    assert_eq!(kinds("case")[0], TokenKind::Ident("case".into()));
    assert_eq!(kinds("default")[0], TokenKind::Ident("default".into()));
}
