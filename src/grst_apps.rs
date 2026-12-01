use crate::grst_http::{url_decode, url_encode};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub name: String,
    pub phone: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarEntry {
    pub date: String,
    pub time: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub done: bool,
    pub title: String,
}

#[derive(Clone, Default)]
pub struct Organizer {
    pub contacts: Vec<Contact>,
    pub calendar: Vec<CalendarEntry>,
    pub tasks: Vec<Task>,
}

impl Organizer {
    pub fn load(path: &Path) -> Result<Self, String> {
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("Nie można odczytać danych: {error}")),
        };
        let mut organizer = Self::default();
        for (index, line) in contents.lines().enumerate() {
            let fields: Vec<&str> = line.split('\t').collect();
            let line_number = index + 1;
            match fields.as_slice() {
                ["C", name, phone, email] => organizer.contacts.push(Contact {
                    name: url_decode(name),
                    phone: url_decode(phone),
                    email: url_decode(email),
                }),
                ["E", date, time, title] => organizer.calendar.push(CalendarEntry {
                    date: url_decode(date),
                    time: url_decode(time),
                    title: url_decode(title),
                }),
                ["T", done, title] if *done == "0" || *done == "1" => {
                    organizer.tasks.push(Task {
                        done: *done == "1",
                        title: url_decode(title),
                    });
                }
                _ => {
                    return Err(format!(
                        "Nieprawidłowy wiersz {} w pliku danych",
                        line_number
                    ))
                }
            }
        }
        Ok(organizer)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path
            .parent()
            .ok_or_else(|| "Nieprawidłowa ścieżka pliku danych".to_string())?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Nie można utworzyć katalogu danych: {error}"))?;

        let mut contents = String::new();
        for contact in &self.contacts {
            contents.push_str(&format!(
                "C\t{}\t{}\t{}\n",
                url_encode(&contact.name),
                url_encode(&contact.phone),
                url_encode(&contact.email)
            ));
        }
        for entry in &self.calendar {
            contents.push_str(&format!(
                "E\t{}\t{}\t{}\n",
                url_encode(&entry.date),
                url_encode(&entry.time),
                url_encode(&entry.title)
            ));
        }
        for task in &self.tasks {
            contents.push_str(&format!(
                "T\t{}\t{}\n",
                if task.done { "1" } else { "0" },
                url_encode(&task.title)
            ));
        }

        let temporary = path.with_extension("tmp");
        fs::write(&temporary, contents)
            .map_err(|error| format!("Nie można zapisać danych tymczasowych: {error}"))?;
        fs::rename(&temporary, path)
            .map_err(|error| format!("Nie można zatwierdzić zapisu danych: {error}"))
    }
}

pub fn organizer_path() -> Result<PathBuf, String> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or_else(|| "Nieznany katalog domowy użytkownika".to_string())?;
    Ok(data_home.join("grst-n9000").join("organizer.tsv"))
}

struct Expression<'a> {
    input: &'a [u8],
    position: usize,
}

impl Expression<'_> {
    fn skip_spaces(&mut self) {
        while self
            .input
            .get(self.position)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.position += 1;
        }
    }

    fn consume(&mut self, expected: u8) -> bool {
        self.skip_spaces();
        if self.input.get(self.position) == Some(&expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn expression(&mut self) -> Result<f64, String> {
        let mut value = self.term()?;
        loop {
            if self.consume(b'+') {
                value += self.term()?;
            } else if self.consume(b'-') {
                value -= self.term()?;
            } else {
                return Ok(value);
            }
        }
    }

    fn term(&mut self) -> Result<f64, String> {
        let mut value = self.unary()?;
        loop {
            if self.consume(b'*') {
                value *= self.unary()?;
            } else if self.consume(b'/') {
                let divisor = self.unary()?;
                if divisor == 0.0 {
                    return Err("Dzielenie przez zero".to_string());
                }
                value /= divisor;
            } else {
                return Ok(value);
            }
        }
    }

    fn unary(&mut self) -> Result<f64, String> {
        if self.consume(b'+') {
            self.unary()
        } else if self.consume(b'-') {
            Ok(-self.unary()?)
        } else {
            self.primary()
        }
    }

    fn primary(&mut self) -> Result<f64, String> {
        if self.consume(b'(') {
            let value = self.expression()?;
            if !self.consume(b')') {
                return Err("Brak nawiasu zamykającego".to_string());
            }
            return Ok(value);
        }

        self.skip_spaces();
        let start = self.position;
        while self
            .input
            .get(self.position)
            .is_some_and(|byte| byte.is_ascii_digit() || *byte == b'.' || *byte == b',')
        {
            self.position += 1;
        }
        if start == self.position {
            return Err("Oczekiwano liczby".to_string());
        }
        let literal = std::str::from_utf8(&self.input[start..self.position])
            .map_err(|_| "Nieprawidłowa liczba".to_string())?
            .replace(',', ".");
        literal
            .parse::<f64>()
            .map_err(|_| "Nieprawidłowa liczba".to_string())
    }
}

pub fn calculate(input: &str) -> Result<f64, String> {
    let mut expression = Expression {
        input: input.as_bytes(),
        position: 0,
    };
    let result = expression.expression()?;
    expression.skip_spaces();
    if expression.position != expression.input.len() {
        return Err("Nieobsługiwany znak w działaniu".to_string());
    }
    if !result.is_finite() {
        return Err("Wynik poza zakresem".to_string());
    }
    Ok(result)
}

pub fn convert_units(value: f64, from: &str, to: &str) -> Result<f64, String> {
    let from = from.trim().to_ascii_lowercase();
    let to = to.trim().to_ascii_lowercase();
    if let Some(result) = convert_temperature(value, &from, &to) {
        return result;
    }
    let (from_group, from_factor) =
        unit_factor(&from).ok_or_else(|| format!("Nieznana jednostka: {from}"))?;
    let (to_group, to_factor) =
        unit_factor(&to).ok_or_else(|| format!("Nieznana jednostka: {to}"))?;
    if from_group != to_group {
        return Err("Nie można mieszać różnych rodzajów jednostek".to_string());
    }
    let result = value * from_factor / to_factor;
    if result.is_finite() {
        Ok(result)
    } else {
        Err("Wynik poza zakresem".to_string())
    }
}

fn unit_factor(unit: &str) -> Option<(&'static str, f64)> {
    match unit {
        "m" | "meter" | "meters" => Some(("length", 1.0)),
        "km" => Some(("length", 1000.0)),
        "cm" => Some(("length", 0.01)),
        "mm" => Some(("length", 0.001)),
        "mi" => Some(("length", 1609.344)),
        "ft" => Some(("length", 0.3048)),
        "kg" => Some(("mass", 1.0)),
        "g" => Some(("mass", 0.001)),
        "lb" => Some(("mass", 0.45359237)),
        "oz" => Some(("mass", 0.028349523125)),
        _ => None,
    }
}

fn convert_temperature(value: f64, from: &str, to: &str) -> Option<Result<f64, String>> {
    let celsius = match from {
        "c" | "°c" => value,
        "f" | "°f" => (value - 32.0) * 5.0 / 9.0,
        "k" => value - 273.15,
        _ => return None,
    };
    let result = match to {
        "c" | "°c" => celsius,
        "f" | "°f" => celsius * 9.0 / 5.0 + 32.0,
        "k" => celsius + 273.15,
        _ => return Some(Err(format!("Nieznana jednostka: {to}"))),
    };
    Some(if result.is_finite() {
        Ok(result)
    } else {
        Err("Wynik poza zakresem".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::{calculate, convert_units, CalendarEntry, Contact, Organizer, Task};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn calculator_respects_operator_precedence_and_parentheses() {
        assert_eq!(calculate("2 + 3 * (4 - 1)").unwrap(), 11.0);
        assert_eq!(calculate("-2.5 * 2").unwrap(), -5.0);
        assert!(calculate("1 / 0").is_err());
        assert!(calculate("1 +").is_err());
    }

    #[test]
    fn converter_supports_length_weight_and_temperature() {
        assert!((convert_units(1.0, "km", "mi").unwrap() - 0.621371).abs() < 0.00001);
        assert_eq!(convert_units(1000.0, "g", "kg").unwrap(), 1.0);
        assert_eq!(convert_units(0.0, "C", "F").unwrap(), 32.0);
        assert!(convert_units(1.0, "km", "kg").is_err());
    }

    #[test]
    fn organizer_persists_unicode_and_delimiters() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = PathBuf::from(std::env::temp_dir()).join(format!(
            "grst-organizer-{}-{unique}.tsv",
            std::process::id()
        ));
        let organizer = Organizer {
            contacts: vec![Contact {
                name: "Żaneta\tNowak".to_string(),
                phone: "+48 123".to_string(),
                email: "z@example.test".to_string(),
            }],
            calendar: vec![CalendarEntry {
                date: "2026-11-23".to_string(),
                time: "15:30".to_string(),
                title: "Spotkanie".to_string(),
            }],
            tasks: vec![Task {
                done: true,
                title: "Zrobić zakupy".to_string(),
            }],
        };

        organizer.save(&path).unwrap();
        let loaded = Organizer::load(&path).unwrap();
        let _ = std::fs::remove_file(path);

        assert_eq!(loaded.contacts, organizer.contacts);
        assert_eq!(loaded.calendar, organizer.calendar);
        assert_eq!(loaded.tasks, organizer.tasks);
    }
}
