use crate::error::{KernelError, KernelResult};
use std::collections::BTreeSet;

const MAX_EXPRESSION_DEPTH: usize = 128;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    StringLiteral(String),
    Parameter(String),
    PointCoord {
        point: String,
        axis: Axis,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Comparison {
        op: ComparisonOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Axis {
    X,
    Y,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnaryOp {
    Plus,
    Minus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonOp {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExpressionDependencies {
    pub parameters: BTreeSet<String>,
    pub points: BTreeSet<String>,
    pub length_entities: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64, usize),
    Ident(String, usize),
    StringLiteral(String, usize),
    Op(&'static str, usize),
    End(usize),
}

impl Token {
    fn pos(&self) -> usize {
        match self {
            Self::Number(_, pos)
            | Self::Ident(_, pos)
            | Self::StringLiteral(_, pos)
            | Self::Op(_, pos)
            | Self::End(pos) => *pos,
        }
    }
}

fn tokenize(input: &str) -> KernelResult<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        let byte_pos = i;
        if ch == '"' {
            let start = byte_pos;
            i += 1;
            let mut value = String::new();
            let mut closed = false;
            while i < chars.len() {
                match chars[i] {
                    '"' => {
                        closed = true;
                        i += 1;
                        break;
                    }
                    '\\' => {
                        i += 1;
                        if i >= chars.len() {
                            return Err(KernelError::parse("Unterminated string escape", start));
                        }
                        let escaped = match chars[i] {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            '"' => '"',
                            '\\' => '\\',
                            other => {
                                return Err(KernelError::parse(
                                    format!("Invalid string escape \\{other}"),
                                    start,
                                ));
                            }
                        };
                        value.push(escaped);
                        i += 1;
                    }
                    other => {
                        value.push(other);
                        i += 1;
                    }
                }
            }
            if !closed {
                return Err(KernelError::parse("Unterminated string", start));
            }
            tokens.push(Token::StringLiteral(value, start));
            continue;
        }
        if ch.is_ascii_digit()
            || (ch == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            let start = byte_pos;
            let start_char = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i < chars.len() && chars[i] == '.' {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let raw: String = chars[start_char..i].iter().collect();
            if raw == "." || raw.parse::<f64>().is_err() {
                return Err(KernelError::parse("Invalid number", start));
            }
            let mut value = raw.parse::<f64>().unwrap_or(0.0);
            let suffix_start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            if i > suffix_start {
                let suffix: String = chars[suffix_start..i].iter().collect();
                let scale = match suffix.as_str() {
                    "mm" => 1.0,
                    "cm" => 10.0,
                    "in" => 25.4,
                    _ => {
                        return Err(KernelError::parse(
                            format!("Invalid unit suffix \"{suffix}\""),
                            suffix_start,
                        ));
                    }
                };
                value *= scale;
            }
            tokens.push(Token::Number(value, start));
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = byte_pos;
            let start_char = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(Token::Ident(chars[start_char..i].iter().collect(), start));
            continue;
        }
        let two = if i + 1 < chars.len() {
            Some([chars[i], chars[i + 1]].iter().collect::<String>())
        } else {
            None
        };
        if let Some(two) = two {
            if matches!(two.as_str(), "==" | "!=" | "<=" | ">=") {
                tokens.push(Token::Op(
                    match two.as_str() {
                        "==" => "==",
                        "!=" => "!=",
                        "<=" => "<=",
                        _ => ">=",
                    },
                    byte_pos,
                ));
                i += 2;
                continue;
            }
        }
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '(' | ')' | ',' | '.' | '<' | '>'
        ) {
            tokens.push(Token::Op(
                match ch {
                    '+' => "+",
                    '-' => "-",
                    '*' => "*",
                    '/' => "/",
                    '(' => "(",
                    ')' => ")",
                    ',' => ",",
                    '.' => ".",
                    '<' => "<",
                    _ => ">",
                },
                byte_pos,
            ));
            i += 1;
            continue;
        }
        return Err(KernelError::parse(
            format!("Unexpected character \"{ch}\""),
            byte_pos,
        ));
    }
    tokens.push(Token::End(chars.len()));
    Ok(tokens)
}

pub fn parse_expression(input: &str) -> KernelResult<Expr> {
    if input.trim().is_empty() {
        return Err(KernelError::parse("Expression cannot be empty", 0));
    }
    let tokens = tokenize(input)?;
    let mut parser = Parser { tokens, index: 0 };
    let ast = parser.parse_comparison(0)?;
    match parser.peek() {
        Token::End(_) => {
            if expression_depth(&ast) > MAX_EXPRESSION_DEPTH {
                return Err(KernelError::parse(
                    "Expression nesting is too deep",
                    input.len(),
                ));
            }
            Ok(ast)
        }
        Token::Op(")", pos) => Err(KernelError::parse("Unmatched parenthesis", *pos)),
        token => Err(KernelError::parse("Unexpected token", token.pos())),
    }
}

fn expression_depth(ast: &Expr) -> usize {
    let mut deepest = 0;
    let mut stack = vec![(ast, 1usize)];
    while let Some((node, depth)) = stack.pop() {
        deepest = deepest.max(depth);
        let child_depth = depth + 1;
        match node {
            Expr::Number(_)
            | Expr::StringLiteral(_)
            | Expr::Parameter(_)
            | Expr::PointCoord { .. } => {}
            Expr::Unary { operand, .. } => stack.push((operand, child_depth)),
            Expr::Binary { left, right, .. } | Expr::Comparison { left, right, .. } => {
                stack.push((left, child_depth));
                stack.push((right, child_depth));
            }
            Expr::Call { args, .. } => {
                for arg in args {
                    stack.push((arg, child_depth));
                }
            }
        }
    }
    deepest
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.index]
    }

    fn take(&mut self) -> Token {
        let token = self.tokens[self.index].clone();
        self.index += 1;
        token
    }

    fn consume_op(&mut self, op: &str) -> bool {
        if matches!(self.peek(), Token::Op(candidate, _) if *candidate == op) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn expect_op(&mut self, op: &str, message: &str) -> KernelResult<usize> {
        let token = self.take();
        if let Token::Op(candidate, pos) = token {
            if candidate == op {
                return Ok(pos);
            }
        }
        Err(KernelError::parse(message, token.pos()))
    }

    fn parse_comparison(&mut self, depth: usize) -> KernelResult<Expr> {
        if depth > MAX_EXPRESSION_DEPTH {
            return Err(KernelError::parse(
                "Expression nesting is too deep",
                self.peek().pos(),
            ));
        }
        let mut left = self.parse_additive(depth)?;
        if let Token::Op(op, _) = self.peek() {
            let comparison = match *op {
                "==" => Some(ComparisonOp::Equal),
                "!=" => Some(ComparisonOp::NotEqual),
                "<" => Some(ComparisonOp::Less),
                "<=" => Some(ComparisonOp::LessOrEqual),
                ">" => Some(ComparisonOp::Greater),
                ">=" => Some(ComparisonOp::GreaterOrEqual),
                _ => None,
            };
            if let Some(op) = comparison {
                self.take();
                let right = self.parse_additive(depth)?;
                left = Expr::Comparison {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                };
            }
        }
        Ok(left)
    }

    fn parse_additive(&mut self, depth: usize) -> KernelResult<Expr> {
        let mut left = self.parse_multiplicative(depth)?;
        loop {
            let op = match self.peek() {
                Token::Op("+", _) => BinaryOp::Add,
                Token::Op("-", _) => BinaryOp::Subtract,
                _ => break,
            };
            self.take();
            let right = self.parse_multiplicative(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self, depth: usize) -> KernelResult<Expr> {
        let mut left = self.parse_unary(depth)?;
        loop {
            let op = match self.peek() {
                Token::Op("*", _) => BinaryOp::Multiply,
                Token::Op("/", _) => BinaryOp::Divide,
                _ => break,
            };
            self.take();
            let right = self.parse_unary(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self, depth: usize) -> KernelResult<Expr> {
        if depth > MAX_EXPRESSION_DEPTH {
            return Err(KernelError::parse(
                "Expression nesting is too deep",
                self.peek().pos(),
            ));
        }
        if self.consume_op("+") {
            return Ok(Expr::Unary {
                op: UnaryOp::Plus,
                operand: Box::new(self.parse_unary(depth + 1)?),
            });
        }
        if self.consume_op("-") {
            return Ok(Expr::Unary {
                op: UnaryOp::Minus,
                operand: Box::new(self.parse_unary(depth + 1)?),
            });
        }
        self.parse_primary(depth)
    }

    fn parse_primary(&mut self, depth: usize) -> KernelResult<Expr> {
        let token = self.take();
        match token {
            Token::Number(value, _) => Ok(Expr::Number(value)),
            Token::StringLiteral(value, _) => Ok(Expr::StringLiteral(value)),
            Token::Ident(name, ident_pos) => {
                if self.consume_op("(") {
                    if name == "point" {
                        let arg = self.take();
                        let point = match arg {
                            Token::StringLiteral(value, _) => value,
                            token => {
                                return Err(KernelError::parse(
                                    "point() expects a quoted point name",
                                    token.pos(),
                                ));
                            }
                        };
                        self.expect_op(")", "Unmatched parenthesis in point reference")?;
                        self.expect_op(".", "point reference must be followed by .x or .y")?;
                        let axis_token = self.take();
                        let axis = match axis_token {
                            Token::Ident(axis, _) if axis == "x" => Axis::X,
                            Token::Ident(axis, _) if axis == "y" => Axis::Y,
                            token => {
                                return Err(KernelError::parse(
                                    "point reference must end in .x or .y",
                                    token.pos(),
                                ));
                            }
                        };
                        return Ok(Expr::PointCoord { point, axis });
                    }

                    let mut args = Vec::new();
                    if !self.consume_op(")") {
                        loop {
                            args.push(self.parse_comparison(depth + 1)?);
                            if self.consume_op(",") {
                                continue;
                            }
                            self.expect_op(")", "Unmatched parenthesis in function call")?;
                            break;
                        }
                    }
                    validate_function_call(&name, args.len(), ident_pos)?;
                    return Ok(Expr::Call { name, args });
                }
                Ok(Expr::Parameter(name))
            }
            Token::Op("(", _) => {
                let inner = self.parse_comparison(depth + 1)?;
                self.expect_op(")", "Unmatched parenthesis")?;
                Ok(inner)
            }
            Token::End(pos) => Err(KernelError::parse("Unexpected end of expression", pos)),
            token => Err(KernelError::parse("Unexpected token", token.pos())),
        }
    }
}

fn validate_function_call(name: &str, arity: usize, pos: usize) -> KernelResult<()> {
    let expected = match name {
        "sqrt" | "abs" => 1,
        "round" | "min" | "max" => 2,
        "select" | "len" => 3,
        _ => {
            return Err(KernelError::parse(
                format!("Unknown function \"{name}\""),
                pos,
            ));
        }
    };
    if arity != expected {
        return Err(KernelError::parse(
            format!("Function \"{name}\" expects {expected} arguments, got {arity}"),
            pos,
        ));
    }
    Ok(())
}

pub fn expression_dependencies(ast: &Expr) -> ExpressionDependencies {
    let mut deps = ExpressionDependencies::default();
    collect_dependencies(ast, &mut deps);
    deps
}

fn collect_dependencies(ast: &Expr, deps: &mut ExpressionDependencies) {
    match ast {
        Expr::Number(_) | Expr::StringLiteral(_) => {}
        Expr::Parameter(name) => {
            deps.parameters.insert(name.clone());
        }
        Expr::PointCoord { point, .. } => {
            deps.points.insert(point.clone());
        }
        Expr::Unary { operand, .. } => collect_dependencies(operand, deps),
        Expr::Binary { left, right, .. } | Expr::Comparison { left, right, .. } => {
            collect_dependencies(left, deps);
            collect_dependencies(right, deps);
        }
        Expr::Call { name, args } => {
            if name == "len" {
                if let Some(Expr::StringLiteral(entity)) = args.first() {
                    deps.length_entities.insert(entity.clone());
                }
                for arg in args.iter().skip(1) {
                    if let Expr::StringLiteral(point) = arg {
                        deps.points.insert(point.clone());
                    }
                }
            }
            for arg in args {
                collect_dependencies(arg, deps);
            }
        }
    }
}
