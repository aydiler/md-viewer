//! The languages code blocks are coloured in (md-viewer devlog 285).
//!
//! syntect's own definitions lack TypeScript, TOML, Kotlin, Swift, Dockerfile
//! and many more. The `two-face` crate has those of the `bat` project, except
//! for the few that need a regex engine written in C; PowerShell, one of
//! them, has a small definition here.

use std::sync::{Arc, LazyLock};
use syntect::parsing::{SyntaxDefinition, SyntaxReference, SyntaxSet, SyntaxSetBuilder};

/// Every bundled language but PowerShell.
pub(crate) static BUNDLED: LazyLock<Arc<SyntaxSet>> =
    LazyLock::new(|| Arc::new(two_face::syntax::extra_newlines()));

/// By itself: adding a language to the large set takes half a second.
static POWERSHELL_SET: LazyLock<SyntaxSet> = LazyLock::new(|| {
    let mut builder = SyntaxSetBuilder::new();
    match SyntaxDefinition::load_from_str(POWERSHELL, true, None) {
        Ok(syntax) => builder.add(syntax),
        Err(error) => debug_assert!(false, "{error}"),
    }
    builder.build()
});

/// Names people write that no definition has: what they mean.
const ALIASES: [(&str, &str); 36] = [
    ("batch", "bat"),
    ("cjs", "js"),
    ("console", "sh"),
    ("cron", "crontab"),
    ("csharp", "cs"),
    ("docker", "dockerfile"),
    ("containerfile", "dockerfile"),
    ("fsharp", "f#"),
    ("golang", "go"),
    ("graphviz", "dot"),
    ("gomod", "go.mod"),
    ("ipython", "py"),
    ("json5", "json"),
    ("jsonc", "json"),
    ("jsonl", "json"),
    ("jsonld", "json"),
    ("geojson", "json"),
    ("webmanifest", "json"),
    ("jsx", "tsx"),
    ("ksh", "sh"),
    ("mjs", "js"),
    ("ndjson", "json"),
    ("node", "js"),
    ("obj-c", "objective-c"),
    ("objc", "objective-c"),
    ("objectivec", "objective-c"),
    ("python2", "py"),
    ("python3", "py"),
    ("s", "r"),
    ("shell", "sh"),
    ("shell-session", "sh"),
    ("shellscript", "sh"),
    ("shellsession", "sh"),
    ("viml", "vim"),
    ("vimscript", "vim"),
    ("xhtml", "html"),
];

/// The language's name in the text after a code block's opening fence:
/// `rust` in `rust,ignore`, `js` in `js title="a.js"`, `python` in
/// `{.python}`.
fn name_of(info: &str) -> &str {
    let ends = |c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '{' | '}');
    let info = info.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '{' | '.'));
    info.split(ends).next().unwrap_or_default()
}

/// The language a code block names, and the set it belongs to. `syntaxes` are
/// those of the viewer, to which a program may have added its own.
pub(crate) fn find<'a>(
    syntaxes: &'a SyntaxSet,
    info: &str,
) -> Option<(&'a SyntaxReference, &'a SyntaxSet)> {
    let name = name_of(info);
    if name.is_empty() {
        return None;
    }
    let in_set = |name| {
        let syntax = syntaxes.find_syntax_by_token(name)?;
        Some((syntax, syntaxes))
    };
    let alias = || {
        let (_, means) = ALIASES
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(name))?;
        in_set(means)
    };
    let powershell = || {
        let names = ["powershell", "pwsh", "ps1", "psm1", "psd1", "ps"];
        let set = names
            .iter()
            .any(|known| known.eq_ignore_ascii_case(name))
            .then(|| &*POWERSHELL_SET)?;
        Some((set.find_syntax_by_extension("ps1")?, set))
    };
    // First as it stands: some names have a space or a dot in them.
    in_set(info.trim())
        .or_else(|| in_set(name))
        .or_else(alias)
        .or_else(powershell)
}

/// What people put into documents: scripts and commands, not every rule of
/// the language.
const POWERSHELL: &str = r##"%YAML 1.2
---
name: PowerShell
file_extensions: [ps1]
scope: source.powershell
variables:
  name: '[A-Za-z_][A-Za-z0-9_]*'
contexts:
  main:
    - match: '<#'
      scope: punctuation.definition.comment.powershell
      push: block_comment
    - match: '#.*$'
      scope: comment.line.number-sign.powershell
    - match: '@"(?=\s*$)'
      scope: punctuation.definition.string.begin.powershell
      push: here_string
    - match: "@'(?=\\s*$)"
      scope: punctuation.definition.string.begin.powershell
      push: raw_here_string
    - match: '"'
      scope: punctuation.definition.string.begin.powershell
      push: string
    - match: "'"
      scope: punctuation.definition.string.begin.powershell
      push: raw_string
    - include: variable
    - match: '(?i)\b(begin|break|catch|class|continue|data|do|dynamicparam|else|elseif|end|enum|exit|filter|finally|for|foreach|from|function|if|in|param|process|return|switch|throw|trap|try|until|using|while|workflow)\b(?!-)'
      scope: keyword.control.powershell
    - match: '(?i)(?<![\w-])-(not|and|or|xor|bnot|band|bor|bxor|shl|shr|[ci]?(eq|ne|gt|ge|lt|le|like|notlike|match|notmatch|contains|notcontains|in|notin|replace|split)|join|is|isnot|as|f)\b'
      scope: keyword.operator.powershell
    - match: '(?<![\w-])-{{name}}'
      scope: variable.parameter.option.powershell
    - match: '\b[A-Za-z]+-[A-Za-z][A-Za-z0-9]*\b'
      scope: support.function.powershell
    - match: '(\[)([A-Za-z_][\w.]*(?:\[\])?)(\])'
      captures:
        1: punctuation.section.brackets.powershell
        2: storage.type.powershell
        3: punctuation.section.brackets.powershell
    - match: '(?i)\b(0x[0-9a-f]+|[0-9]+(\.[0-9]+)?(e[+-]?[0-9]+)?)(kb|mb|gb|tb|pb)?\b'
      scope: constant.numeric.powershell
    - match: '\|\||&&|\||[-+*/%]?=|[+*/%]'
      scope: keyword.operator.powershell
  variable:
    - match: '(?i)\$(true|false|null)\b'
      scope: constant.language.powershell
    - match: '\$(?:{{name}}:)?{{name}}|\$\{[^}]*\}|\$[$?^]|\$_\b'
      scope: variable.other.powershell
  expression:
    - match: '\$\('
      scope: punctuation.section.interpolation.begin.powershell
      push: subexpression
  subexpression:
    - meta_scope: source.powershell
    - match: '\)'
      scope: punctuation.section.interpolation.end.powershell
      pop: true
    - match: '\('
      push: parentheses
    - include: main
  parentheses:
    - match: '\)'
      pop: true
    - match: '\('
      push: parentheses
    - include: main
  block_comment:
    - meta_scope: comment.block.powershell
    - match: '#>'
      scope: punctuation.definition.comment.powershell
      pop: true
  string:
    - meta_scope: string.quoted.double.powershell
    - match: '`.|""'
      scope: constant.character.escape.powershell
    - match: '"'
      scope: punctuation.definition.string.end.powershell
      pop: true
    - include: expression
    - include: variable
  raw_string:
    - meta_scope: string.quoted.single.powershell
    - match: "''"
      scope: constant.character.escape.powershell
    - match: "'"
      scope: punctuation.definition.string.end.powershell
      pop: true
  here_string:
    - meta_scope: string.quoted.double.powershell
    - match: '^"@'
      scope: punctuation.definition.string.end.powershell
      pop: true
    - include: expression
    - include: variable
  raw_here_string:
    - meta_scope: string.quoted.single.powershell
    - match: "^'@"
      scope: punctuation.definition.string.end.powershell
      pop: true
"##;

#[cfg(test)]
mod tests {
    use super::*;
    use syntect::{easy::ScopeRegionIterator, parsing::ScopeStack};

    fn name(info: &str) -> Option<&str> {
        find(&BUNDLED, info).map(|(syntax, _)| syntax.name.as_str())
    }

    #[test]
    fn the_names_people_write_are_known() {
        for (info, language) in [
            ("typescript", "TypeScript"),
            ("ts", "TypeScript"),
            ("tsx", "TypeScriptReact"),
            ("jsx", "TypeScriptReact"),
            ("toml", "TOML"),
            ("kotlin", "Kotlin"),
            ("swift", "Swift"),
            ("Dockerfile", "Dockerfile"),
            ("docker", "Dockerfile"),
            ("powershell", "PowerShell"),
            ("PS1", "PowerShell"),
            ("jsonc", "JSON"),
            ("shell", "Bourne Again Shell (bash)"),
            ("console", "Bourne Again Shell (bash)"),
            ("golang", "Go"),
            ("csharp", "C#"),
            ("rust", "Rust"),
        ] {
            assert_eq!(name(info), Some(language), "{info}");
        }
        for info in ["", " ", "nolang", "text", "mermaid", "{}"] {
            assert_eq!(name(info), None, "{info:?}");
        }
    }

    #[test]
    fn every_alias_names_a_language() {
        for (alias, means) in ALIASES {
            assert!(name(means).is_some(), "{alias} -> {means}");
            assert!(name(alias).is_some(), "{alias}");
        }
    }

    #[test]
    fn what_follows_the_language_is_left_out() {
        for info in [
            "rust,ignore",
            "rust title=\"a.rs\"",
            "rust:src/a.rs",
            "rust{1,3}",
            "{.rust .numbers}",
            "  rust",
        ] {
            assert_eq!(name(info), Some("Rust"), "{info}");
        }
    }

    /// Nothing syntect's own set knows went missing with it.
    #[test]
    fn no_language_was_lost() {
        let own = SyntaxSet::load_defaults_newlines();
        let lost: Vec<_> = own
            .syntaxes()
            .iter()
            .filter(|syntax| !syntax.hidden)
            .flat_map(|syntax| syntax.file_extensions.iter().chain([&syntax.name]))
            .filter(|token| name(token).is_none())
            .collect();
        assert_eq!(lost, ["tmpl", "tpl"], "file extensions of templates");
    }

    /// The scopes PowerShell's parts get, comments and strings above all:
    /// a missed end would colour the rest of the block.
    #[test]
    fn powershell_is_read() {
        let code = "<# a\nb #> Get-Item -Path $env:HOME # c\n\
                    $x = \"n: $($y.Trim(')')) `\" $z\" + 'it''s' -eq 5\n\
                    @\"\n\"quoted\" $q\n\"@ | foreach { [int]$_ }\n";
        let (syntax, set) = find(&BUNDLED, "powershell").unwrap();
        let mut state = syntect::parsing::ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        let mut found = Vec::new();
        for line in syntect::util::LinesWithEndings::from(code) {
            let ops = state.parse_line(line, set).unwrap();
            for (piece, op) in ScopeRegionIterator::new(&ops, line) {
                stack.apply(op).unwrap();
                let scopes: Vec<_> = stack.as_slice().iter().map(|s| s.build_string()).collect();
                found.push((piece.to_owned(), scopes.join(" ")));
            }
        }
        for (piece, scope) in [
            ("b ", "comment.block"),
            ("Get-Item", "support.function"),
            ("-Path", "variable.parameter"),
            ("$env:HOME", "variable.other"),
            ("# c", "comment.line"),
            ("$z", "string.quoted.double"),
            ("''", "string.quoted.single"),
            ("-eq", "keyword.operator"),
            ("5", "constant.numeric"),
            ("$q", "string.quoted.double"),
            ("foreach", "keyword.control"),
            ("int", "storage.type"),
        ] {
            let scopes = &found.iter().find(|(text, _)| text == piece).expect(piece).1;
            assert!(scopes.contains(scope), "{piece}: {scopes}");
        }
        assert!(!found.last().unwrap().1.contains("string"));
    }
}
