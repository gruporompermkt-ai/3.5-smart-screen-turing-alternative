//! As contas que o usuário cria: "(cpu.uso + gpu.uso) / 2" ou "se(gpu.temp > 80; 1; 0)".

/// Uma conta pronta para ser refeita a cada leitura.
#[derive(Clone, Debug, PartialEq)]
pub enum Formula {
    Number(f64),
    /// Um dado da biblioteca, como `cpu.uso`.
    Data(String),
    Operation(char, Box<Formula>, Box<Formula>),
    Function(Function, Vec<Formula>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Function {
    Min,
    Max,
    Average,
    Abs,
    Root,
    Round,
    If,
}

/// Nome, função e quantos valores ela recebe.
const FUNCTIONS: [(&str, Function, std::ops::RangeInclusive<usize>); 7] = [
    ("min", Function::Min, 1..=20),
    ("max", Function::Max, 1..=20),
    ("media", Function::Average, 1..=20),
    ("abs", Function::Abs, 1..=1),
    ("raiz", Function::Root, 1..=1),
    ("arredonda", Function::Round, 1..=2),
    ("se", Function::If, 3..=3),
];

/// Contas dentro de contas até este limite, para um texto absurdo não derrubar o programa.
const DEEPEST: usize = 40;

struct Reader<'a> {
    text: &'a [char],
    at: usize,
    depth: usize,
}

impl Formula {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text: Vec<char> = text.chars().collect();
        let mut reader = Reader { text: &text, at: 0, depth: 0 };
        let formula = reader.level(0)?;
        match reader.peek() {
            None => Ok(formula),
            Some(c) => Err(format!("não entendi a partir de \"{c}\"")),
        }
    }

    /// Sem valor quando falta algum dado ou a conta não tem resultado, como dividir por zero.
    pub fn value(&self, data: &impl Fn(&str) -> Option<f64>) -> Option<f64> {
        let result = match self {
            Formula::Number(n) => *n,
            Formula::Data(id) => data(id)?,
            Formula::Operation(op, a, b) => {
                let (a, b) = (a.value(data)?, b.value(data)?);
                let truth = |t: bool| f64::from(u8::from(t));
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' => a / b,
                    '^' => a.powf(b),
                    '>' => truth(a > b),
                    '<' => truth(a < b),
                    '≥' => truth(a >= b),
                    '≤' => truth(a <= b),
                    _ => truth(a == b),
                }
            }
            Formula::Function(Function::If, args) => {
                args[if args[0].value(data)? != 0.0 { 1 } else { 2 }].value(data)?
            }
            Formula::Function(function, args) => {
                let values: Option<Vec<f64>> = args.iter().map(|a| a.value(data)).collect();
                let v = values?;
                match function {
                    Function::Min => v.iter().copied().fold(f64::INFINITY, f64::min),
                    Function::Max => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    Function::Average => v.iter().sum::<f64>() / v.len() as f64,
                    Function::Abs => v[0].abs(),
                    Function::Root => v[0].sqrt(),
                    _ => {
                        let by = 10f64.powf(v.get(1).copied().unwrap_or(0.0).clamp(0.0, 6.0).round());
                        (v[0] * by).round() / by
                    }
                }
            }
        };
        result.is_finite().then_some(result)
    }

    /// Os dados que a conta usa.
    pub fn uses(&self) -> Vec<&str> {
        match self {
            Formula::Number(_) => Vec::new(),
            Formula::Data(id) => vec![id],
            Formula::Operation(_, a, b) => [a.uses(), b.uses()].concat(),
            Formula::Function(_, args) => args.iter().flat_map(Formula::uses).collect(),
        }
    }
}

impl Reader<'_> {
    /// Próximo caractere que não é espaço.
    fn peek(&mut self) -> Option<char> {
        while self.text.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
        self.text.get(self.at).copied()
    }

    fn take(&mut self, wanted: char) -> bool {
        let found = self.peek() == Some(wanted);
        self.at += usize::from(found);
        found
    }

    /// O operador a seguir, se for deste nível: comparação, soma, multiplicação ou potência.
    fn operator(&mut self, level: usize) -> Option<char> {
        let c = self.peek()?;
        let next = self.text.get(self.at + 1).copied();
        let (op, size) = match (c, next) {
            ('>', Some('=')) => ('≥', 2),
            ('<', Some('=')) => ('≤', 2),
            ('=', Some('=')) => ('=', 2),
            ('×', _) => ('*', 1),
            ('÷', _) => ('/', 1),
            _ => (c, 1),
        };
        let found = ["><≥≤=", "+-", "*/", "^"][level].contains(op);
        self.at += if found { size } else { 0 };
        found.then_some(op)
    }

    fn level(&mut self, level: usize) -> Result<Formula, String> {
        if level == 4 {
            return self.single();
        }
        let mut left = self.level(level + 1)?;
        while let Some(op) = self.operator(level) {
            let right = self.level(level + 1)?;
            left = Formula::Operation(op, left.into(), right.into());
        }
        Ok(left)
    }

    fn single(&mut self) -> Result<Formula, String> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err("a conta tem parênteses demais".into());
        }
        let result = match self.peek() {
            None => Err("a conta está incompleta".into()),
            Some('-') => {
                self.at += 1;
                Ok(Formula::Operation('-', Formula::Number(0.0).into(), self.single()?.into()))
            }
            Some('(') => {
                self.at += 1;
                let inside = self.level(0)?;
                if self.take(')') { Ok(inside) } else { Err("falta fechar um parêntese".into()) }
            }
            Some(c) if c.is_ascii_digit() => self.number(),
            Some(c) if c.is_alphabetic() => self.word(),
            Some(c) => Err(format!("não entendi \"{c}\"")),
        };
        self.depth -= 1;
        result
    }

    /// Aceita "0.95" e "0,95". Vírgula entre dois algarismos é decimal, e não separa valores.
    fn number(&mut self) -> Result<Formula, String> {
        let digit = |i: usize| self.text.get(i).is_some_and(char::is_ascii_digit);
        let start = self.at;
        let mut end = start;
        while digit(end) || (matches!(self.text.get(end), Some('.' | ',')) && digit(end + 1)) {
            end += 1;
        }
        self.at = end;
        let text: String = self.text[start..end].iter().collect::<String>().replace(',', ".");
        text.parse().map(Formula::Number).map_err(|_| format!("\"{text}\" não é um número"))
    }

    fn word(&mut self) -> Result<Formula, String> {
        let start = self.at;
        let inside = |c: &char| c.is_alphanumeric() || matches!(c, '.' | '_');
        while self.text.get(self.at).is_some_and(inside) {
            self.at += 1;
        }
        let word: String = self.text[start..self.at].iter().collect();
        if !self.take('(') {
            return Ok(Formula::Data(word));
        }
        let name = word.to_lowercase().replace('é', "e");
        let Some((_, function, count)) = FUNCTIONS.into_iter().find(|(n, ..)| *n == name) else {
            return Err(format!("não conheço a função \"{word}\""));
        };
        let mut args = vec![self.level(0)?];
        while self.take(';') || self.take(',') {
            args.push(self.level(0)?);
        }
        if !self.take(')') {
            return Err(format!("falta fechar o parêntese de \"{word}\""));
        }
        if !count.contains(&args.len()) {
            return Err(format!("\"{word}\" não funciona com {} valores", args.len()));
        }
        Ok(Formula::Function(function, args))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> Option<f64> {
        let data = |id: &str| match id {
            "cpu.uso" => Some(40.0),
            "gpu.uso" => Some(80.0),
            "gpu.watts" => Some(200.0),
            _ => None,
        };
        Formula::parse(text).unwrap_or_else(|e| panic!("{text}: {e}")).value(&data)
    }

    #[test]
    fn faz_as_contas_na_ordem_certa() {
        for (text, expected) in [
            ("2 + 3 * 4", 14.0),
            ("(2 + 3) * 4", 20.0),
            ("10 - 4 - 3", 3.0),
            ("2 ^ 3 * 2", 16.0),
            ("-2 + 5", 3.0),
            ("2 * -3", -6.0),
            ("(cpu.uso + gpu.uso) / 2", 60.0),
            ("gpu.watts / 1000 * 0,95", 0.19),
            ("max(cpu.uso; gpu.uso)", 80.0),
            ("média(cpu.uso, gpu.uso, 0)", 40.0),
            ("se(gpu.uso >= 80; 1,5; 2)", 1.5),
            ("arredonda(2,456; 1)", 2.5),
            ("abs(cpu.uso - gpu.uso) > 30", 1.0),
            ("raiz(16) ÷ 2 × 3", 6.0),
        ] {
            let got = value(text).unwrap();
            assert!((got - expected).abs() < 1e-9, "{text} deu {got}, esperava {expected}");
        }
    }

    #[test]
    fn sem_dado_ou_sem_resultado_fica_sem_valor() {
        assert_eq!(value("nao.existe + 1"), None);
        assert_eq!(value("1 / 0"), None);
        assert_eq!(value("raiz(-1)"), None);
        // O lado que não é usado não atrapalha.
        assert_eq!(value("se(1; 5; nao.existe)"), Some(5.0));
    }

    #[test]
    fn explica_o_erro_em_vez_de_cair() {
        for bad in ["", "1 +", "(1", "1)", "foo(1)", "se(1; 2)", "2 3", "&", "min()", "1..2"] {
            assert!(Formula::parse(bad).is_err(), "deveria recusar: {bad}");
        }
        assert!(Formula::parse(&"(".repeat(100_000)).is_err());
        assert!(Formula::parse(&"-".repeat(100_000)).is_err());
    }

    #[test]
    fn sabe_quais_dados_usa() {
        assert_eq!(Formula::parse("max(a.b; c) + 1").unwrap().uses(), ["a.b", "c"]);
    }
}
