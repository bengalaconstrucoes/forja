// Avaliador de parâmetros e expressões matemáticas no JSON da cena.
// Permite declarar "params": {"cel_l": 75.5, "parede": 3.0} e usar strings como
// "$cel_l + 2 * $parede" ou "=sqrt($a^2 + $b^2)" em qualquer campo numérico.
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Avalia uma expressão matemática usando o mapa de parâmetros.
/// Aceita +, -, *, /, ^, parênteses, unário +/-, constantes (pi) e funções:
/// sin, cos, tan (em graus ou radianos via deg/rad), sqrt, abs, min, max, deg, rad.
pub fn avaliar_expr(expr: &str, vars: &HashMap<String, f64>) -> Result<f64, String> {
    let s = expr.trim();
    let s = s.strip_prefix('=').unwrap_or(s);
    let mut p = Parser::new(s, vars);
    let val = p.parse_expr()?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err(format!("caractere inesperado em '{}' perto de '{}'", expr, &p.input[p.pos..]));
    }
    if !val.is_finite() {
        return Err(format!("expressão '{}' não resultou em número finito", expr));
    }
    Ok(val)
}

/// Resolve todos os valores em `params` (permitindo que um parâmetro dependa de outro).
pub fn resolver_params(raw: &Map<String, Value>) -> Result<HashMap<String, f64>, String> {
    let mut vars: HashMap<String, f64> = HashMap::new();
    // Até 8 passadas para resolver dependências entre parâmetros fora de ordem.
    let mut pendentes: Vec<(String, Value)> = raw.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for _ in 0..8 {
        if pendentes.is_empty() {
            break;
        }
        let mut proximo = Vec::new();
        let mut progresso = false;
        for (k, v) in pendentes {
            match &v {
                Value::Number(n) => {
                    if let Some(f) = n.as_f64() {
                        vars.insert(k, f);
                        progresso = true;
                    } else {
                        return Err(format!("parâmetro '{k}' inválido"));
                    }
                }
                Value::String(s) => match avaliar_expr(s, &vars) {
                    Ok(f) => {
                        vars.insert(k, f);
                        progresso = true;
                    }
                    Err(_) => proximo.push((k, v)),
                },
                _ => return Err(format!("parâmetro '{k}' precisa ser número ou expressão")),
            }
        }
        pendentes = proximo;
        if !progresso && !pendentes.is_empty() {
            let (k, v) = &pendentes[0];
            if let Value::String(s) = v {
                let err = avaliar_expr(s, &vars).unwrap_err();
                return Err(format!("não consegui resolver parâmetro '{k}': {err}"));
            }
            return Err(format!("não consegui resolver parâmetro '{k}'"));
        }
    }
    Ok(vars)
}

/// Expande expressões com `$var` ou prefixo `=` em um JSON de cena,
/// retornando um novo `Value` pronto para `serde_json::from_value::<Scene>`.
pub fn expandir_cena(raw: &Value) -> Result<Value, String> {
    let Some(obj) = raw.as_object() else {
        return Ok(raw.clone());
    };
    let vars = match obj.get("params") {
        Some(Value::Object(m)) => resolver_params(m)?,
        Some(_) => return Err("'params' precisa ser um objeto {\"nome\": numero_ou_expressao}".into()),
        None => HashMap::new(),
    };
    let mut out = obj.clone();
    // Expande tudo exceto o próprio mapa "params" (que preservamos original).
    for (k, v) in out.iter_mut() {
        if k == "params" {
            continue;
        }
        *v = expandir_valor(v, &vars, k)?;
    }
    Ok(Value::Object(out))
}

fn expandir_valor(v: &Value, vars: &HashMap<String, f64>, ctx: &str) -> Result<Value, String> {
    match v {
        Value::String(s) => {
            let tr = s.trim();
            if tr.starts_with('=') || (!vars.is_empty() && tr.contains('$')) {
                let val = avaliar_expr(tr, vars).map_err(|e| format!("em '{ctx}': {e}"))?;
                let num = serde_json::Number::from_f64(val)
                    .ok_or_else(|| format!("em '{ctx}': valor não finito"))?;
                Ok(Value::Number(num))
            } else {
                Ok(v.clone())
            }
        }
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for (i, item) in arr.iter().enumerate() {
                out.push(expandir_valor(item, vars, &format!("{ctx}[{i}]"))?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, item) in map {
                out.insert(k.clone(), expandir_valor(item, vars, &format!("{ctx}.{k}"))?);
            }
            Ok(Value::Object(out))
        }
        _ => Ok(v.clone()),
    }
}

struct Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    vars: &'a HashMap<String, f64>,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str, vars: &'a HashMap<String, f64>) -> Self {
        Self { input, bytes: input.as_bytes(), pos: 0, vars }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    lhs += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    lhs -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_power()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    lhs *= self.parse_power()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs.abs() < 1e-12 {
                        return Err("divisão por zero".into());
                    }
                    lhs /= rhs;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<f64, String> {
        let base = self.parse_unary()?;
        if let Some(b'^') = self.peek() {
            self.pos += 1;
            let exp = self.parse_power()?;
            return Ok(base.powf(exp));
        }
        Ok(base)
    }

    fn parse_unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_ident(&mut self) -> String {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if c.is_ascii_alphanumeric() || c == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.input[start..self.pos].to_string()
    }

    fn parse_primary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        let Some(&ch) = self.bytes.get(self.pos) else {
            return Err("expressão incompleta".into());
        };
        if ch == b'(' {
            self.pos += 1;
            let v = self.parse_expr()?;
            if self.peek() != Some(b')') {
                return Err("faltou ')' na expressão".into());
            }
            self.pos += 1;
            return Ok(v);
        }
        if ch == b'$' {
            self.pos += 1;
            let name = self.parse_ident();
            if name.is_empty() {
                return Err("nome de variável vazio após '$'".into());
            }
            return self
                .vars
                .get(&name)
                .copied()
                .ok_or_else(|| format!("parâmetro '${name}' não definido em 'params'"));
        }
        if ch.is_ascii_digit() || ch == b'.' {
            let start = self.pos;
            while self.pos < self.bytes.len() {
                let c = self.bytes[self.pos];
                if c.is_ascii_digit() || c == b'.' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let num_str = &self.input[start..self.pos];
            return num_str.parse::<f64>().map_err(|_| format!("número inválido '{num_str}'"));
        }
        if ch.is_ascii_alphabetic() || ch == b'_' {
            let name = self.parse_ident();
            if self.peek() == Some(b'(') {
                self.pos += 1;
                let mut args = Vec::new();
                if self.peek() != Some(b')') {
                    loop {
                        args.push(self.parse_expr()?);
                        match self.peek() {
                            Some(b',') => self.pos += 1,
                            Some(b')') => break,
                            _ => return Err(format!("faltou ')' ou ',' na função '{name}'")),
                        }
                    }
                }
                self.pos += 1;
                return self.eval_fn(&name, &args);
            }
            match name.to_ascii_lowercase().as_str() {
                "pi" => return Ok(std::f64::consts::PI),
                "tau" => return Ok(std::f64::consts::TAU),
                _ => {}
            }
            return self
                .vars
                .get(&name)
                .copied()
                .ok_or_else(|| format!("identificador desconhecido '{name}'"));
        }
        Err(format!("caractere inesperado '{}' na expressão", ch as char))
    }

    fn eval_fn(&self, name: &str, args: &[f64]) -> Result<f64, String> {
        let low = name.to_ascii_lowercase();
        let need1 = |n: &str| -> Result<f64, String> {
            if args.len() != 1 {
                Err(format!("{n}() precisa de 1 argumento"))
            } else {
                Ok(args[0])
            }
        };
        match low.as_str() {
            "sin" => Ok(need1("sin")?.sin()),
            "cos" => Ok(need1("cos")?.cos()),
            "tan" => Ok(need1("tan")?.tan()),
            "sqrt" => {
                let x = need1("sqrt")?;
                if x < 0.0 { Err("sqrt de número negativo".into()) } else { Ok(x.sqrt()) }
            }
            "abs" => Ok(need1("abs")?.abs()),
            "rad" => Ok(need1("rad")?.to_radians()),
            "deg" => Ok(need1("deg")?.to_degrees()),
            "min" => args.iter().copied().reduce(f64::min).ok_or_else(|| "min() sem argumentos".into()),
            "max" => args.iter().copied().reduce(f64::max).ok_or_else(|| "max() sem argumentos".into()),
            _ => Err(format!("função desconhecida '{name}()'")),
        }
    }
}
