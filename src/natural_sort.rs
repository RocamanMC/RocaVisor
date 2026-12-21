use std::cmp::Ordering;

/// Comparación natural insensible a mayúsculas (estilo Explorador de Windows).
/// Ej: "img2.png" < "img10.png".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();

    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ac), Some(&bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    let mut a_zeros = 0usize;
                    while let Some(&c) = ai.peek() {
                        if c == '0' {
                            a_zeros += 1;
                            ai.next();
                        } else {
                            break;
                        }
                    }
                    let mut b_zeros = 0usize;
                    while let Some(&c) = bi.peek() {
                        if c == '0' {
                            b_zeros += 1;
                            bi.next();
                        } else {
                            break;
                        }
                    }

                    let mut a_digits = Vec::new();
                    while let Some(&c) = ai.peek() {
                        if c.is_ascii_digit() {
                            a_digits.push(c);
                            ai.next();
                        } else {
                            break;
                        }
                    }
                    let mut b_digits = Vec::new();
                    while let Some(&c) = bi.peek() {
                        if c.is_ascii_digit() {
                            b_digits.push(c);
                            bi.next();
                        } else {
                            break;
                        }
                    }

                    match a_digits.len().cmp(&b_digits.len()) {
                        Ordering::Equal => {
                            let ord = a_digits.cmp(&b_digits);
                            if ord != Ordering::Equal {
                                return ord;
                            }
                            // Si el valor numérico es idéntico, más ceros a la izquierda va primero
                            // (ej. "01" < "1") para un orden determinista.
                            let zero_ord = b_zeros.cmp(&a_zeros);
                            if zero_ord != Ordering::Equal {
                                // Continuamos solo si hay más caracteres que desempaten,
                                // pero guardamos estabilidad comparando al final si es necesario.
                                if ai.peek().is_none() && bi.peek().is_none() {
                                    return zero_ord;
                                }
                            }
                        }
                        other => return other,
                    }
                } else {
                    let al = ac.to_lowercase();
                    let bl = bc.to_lowercase();
                    let ord = al.cmp(bl);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_numbers_naturally() {
        let mut names = vec!["img10.png", "img2.png", "img1.png", "IMG3.jpg", "a02.png", "a10.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, vec!["a02.png", "a10.png", "img1.png", "img2.png", "IMG3.jpg", "img10.png"]);
    }
}
