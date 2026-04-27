use anyhow::Result;
use tree_sitter::Parser;

pub fn make_parser() -> Result<Parser> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_php::LANGUAGE_PHP.into())?;
    Ok(parser)
}

pub fn parse<'a>(parser: &'a mut Parser, source: &'a [u8]) -> Option<tree_sitter::Tree> {
    parser.parse(source, None)
}
