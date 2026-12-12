//! Local, pure token macros. Replacement bodies are tokenized once. Arguments
//! are expanded before insertion, without ever re-lexing adjacent spellings.
//! Thus only replacement bodies can introduce further calls; their dependency
//! graph must be acyclic, including unused declarations.

use std::collections::HashMap;

use super::{copy, operation, push, storage, Definition, Expansion, Formula, Result, Token};
use crate::errors::parse_error;

fn lex(source: &str, definition: Option<usize>) -> Result<Vec<Token>> {
    let mut chars = source.char_indices().peekable();
    let mut tokens = Vec::new();
    while let Some((start, ch)) = chars.next() {
        super::progress(tokens.len())?;
        if super::super::is_unsupported_control(ch) {
            return Err(parse_error(
                "math",
                source,
                start,
                start + ch.len_utf8(),
                "unsupported control in math",
            ));
        }
        if ch == '\\' {
            let Some((_, first)) = chars.next() else {
                return Err(parse_error(
                    "math",
                    source,
                    start,
                    source.len(),
                    "unfinished command",
                ));
            };
            if first.is_ascii_alphabetic() {
                while chars.next_if(|(_, c)| c.is_ascii_alphabetic()).is_some() {}
            }
        } else if ch == '#'
            && definition.is_some()
            && chars.next_if(|(_, c)| matches!(c, '1'..='9')).is_none()
        {
            return Err(parse_error(
                "math",
                source,
                start,
                start + 1,
                "expected macro parameter #1 through #9",
            ));
        }
        let end = chars.peek().map_or(source.len(), |(pos, _)| *pos);
        push(
            &mut tokens,
            Token {
                spelling: start..end,
                definition,
                expansion: None,
                span: start..end,
            },
        )?;
    }
    Ok(tokens)
}

fn parameter(text: &str) -> Option<usize> {
    text.strip_prefix('#')?.parse().ok()
}

type Names<'a> = HashMap<&'a str, usize>;

fn definitions<'a>(
    formula: &mut Formula,
    macros: &'a [(String, String)],
) -> Result<(Names<'a>, Vec<Vec<Token>>)> {
    let mut names = Names::new();
    names.try_reserve(macros.len()).map_err(|e| storage(&e))?;
    let mut bodies = Vec::new();
    for (i, (name, body)) in macros.iter().enumerate() {
        operation::checkpoint()?;
        if !name
            .strip_prefix('\\')
            .is_some_and(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphabetic()))
            || names.insert(name.as_str(), i).is_some()
        {
            return Err(parse_error(
                "math",
                name,
                0,
                name.len(),
                "expected a unique macro control word",
            ));
        }
        let tokens = lex(body, Some(i)).map_err(|e| e.with_prefix(name))?;
        let mut seen = [false; 9];
        let mut parameters = 0;
        for token in &tokens {
            if let Some(n) = parameter(&body[token.spelling.clone()]) {
                parameters = parameters.max(n);
                seen[n - 1] = true;
            }
        }
        if seen[..parameters].contains(&false) {
            return Err(parse_error(
                "math",
                body,
                0,
                body.len(),
                "macro parameter numbers must be consecutive",
            )
            .with_prefix(name));
        }
        push(
            &mut formula.definitions,
            Definition {
                name: copy(name)?,
                body: copy(body)?,
                parameters,
            },
        )?;
        push(&mut bodies, tokens)?;
    }
    check_cycles(formula, &names, &bodies)?;
    Ok((names, bodies))
}

fn check_cycles(formula: &Formula, names: &Names<'_>, bodies: &[Vec<Token>]) -> Result<()> {
    let mut visited = Vec::new();
    visited.try_reserve(bodies.len()).map_err(|e| storage(&e))?;
    visited.resize(bodies.len(), None);
    let mut stack = Vec::new();
    for start in 0..bodies.len() {
        if visited[start].is_some() {
            continue;
        }
        visited[start] = Some(false);
        push(&mut stack, (start, 0))?;
        while let Some((i, position)) = stack.last_mut() {
            operation::check()?;
            let Some(token) = bodies[*i].get(*position) else {
                visited[*i] = Some(true);
                stack.pop();
                continue;
            };
            *position += 1;
            if let Some(&next) = names.get(formula.spelling(token)) {
                match visited[next] {
                    None => {
                        visited[next] = Some(false);
                        push(&mut stack, (next, 0))?;
                    }
                    Some(false) => {
                        let def = &formula.definitions[*i];
                        return Err(parse_error(
                            "math",
                            &def.body,
                            token.spelling.start,
                            token.spelling.end,
                            "cyclic macro expansion",
                        )
                        .with_prefix(&def.name));
                    }
                    Some(true) => {}
                }
            }
        }
    }
    Ok(())
}

enum Work {
    Read(Token),
    BeginArgument,
    Substitute(usize),
}

/// A single token or one balanced group with the outer braces removed.
fn argument(
    formula: &Formula,
    work: &mut Vec<Work>,
    call: &Token,
    source: &mut Vec<Token>,
) -> Result<Vec<Token>> {
    let mut result = Vec::new();
    let mut depth = 0usize;
    while let Some(Work::Read(token)) = work.pop() {
        operation::check()?;
        if depth == 0 && formula.spelling(&token).trim().is_empty() {
            continue;
        }
        // Do not retain a copy of every inner token at every enclosing
        // call: deeply nested identity macros have linear live storage.
        if let Some(last) = source.last_mut().filter(|last| {
            last.definition == token.definition
                && last.expansion == token.expansion
                && last.spelling.end == token.spelling.start
        }) {
            last.spelling.end = token.spelling.end;
            last.span.end = token.span.end;
        } else {
            push(source, token.clone())?;
        }
        match formula.spelling(&token) {
            "{" => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            "}" if depth == 0 => return Err(formula.error(token.span, "missing macro argument")),
            "}" => {
                depth -= 1;
                if depth == 0 {
                    return Ok(result);
                }
            }
            _ => {}
        }
        push(&mut result, token)?;
        if depth == 0 {
            return Ok(result);
        }
    }
    Err(formula.error(call.span.clone(), "missing or unclosed macro argument"))
}

pub(super) fn expand(formula: &mut Formula, macros: &[(String, String)]) -> Result<()> {
    let input = lex(&formula.source, None)?;
    if macros.is_empty() {
        formula.tokens = input;
        return Ok(());
    }
    let (names, bodies) = definitions(formula, macros)?;
    let mut work = Vec::new();
    for token in input.into_iter().rev() {
        push(&mut work, Work::Read(token))?;
    }
    let mut outputs = vec![Vec::new()];
    let mut position = 0usize;
    while let Some(job) = work.pop() {
        position = position.wrapping_add(1);
        super::progress(position)?;
        match job {
            Work::Read(call) => {
                let Some(&definition) = names.get(formula.spelling(&call)) else {
                    push(outputs.last_mut().unwrap(), call)?;
                    continue;
                };
                let mut arguments = Vec::new();
                let mut inputs = Vec::new();
                for _ in 0..formula.definitions[definition].parameters {
                    let mut source = Vec::new();
                    push(
                        &mut inputs,
                        argument(formula, &mut work, &call, &mut source)?,
                    )?;
                    push(&mut arguments, source)?;
                }
                push(&mut work, Work::Substitute(formula.expansions.len()))?;
                for arg in inputs.into_iter().rev() {
                    for token in arg.into_iter().rev() {
                        push(&mut work, Work::Read(token))?;
                    }
                    push(&mut work, Work::BeginArgument)?;
                }
                push(
                    &mut formula.expansions,
                    Expansion {
                        definition,
                        call,
                        arguments,
                    },
                )?;
            }
            Work::BeginArgument => push(&mut outputs, Vec::new())?,
            Work::Substitute(index) => {
                let expansion = &formula.expansions[index];
                let n = expansion.arguments.len();
                // Each argument has its own output, in parameter order.
                let first = outputs.len() - n;
                for token in bodies[expansion.definition].iter().rev() {
                    if let Some(p) = parameter(formula.spelling(token)) {
                        for (i, arg) in outputs[first + p - 1].iter().rev().enumerate() {
                            super::progress(i + 1)?;
                            let mut arg = arg.clone();
                            arg.expansion.get_or_insert(index);
                            push(&mut work, Work::Read(arg))?;
                        }
                    } else {
                        let mut token = token.clone();
                        token.expansion = Some(index);
                        token.span = expansion.call.span.clone();
                        push(&mut work, Work::Read(token))?;
                    }
                }
                outputs.truncate(first);
            }
        }
    }
    formula.tokens = outputs.pop().unwrap();
    Ok(())
}
