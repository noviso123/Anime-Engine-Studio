//! Legenda com texto de verdade, sem fonte externa: fonte bitmap 5x7 própria
//! desenhada com retângulos do tiny-skia. Suporta maiúsculas, minúsculas,
//! dígitos, pontuação e acentos do português (base + acento composto).

use anime_core::Color;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

type Glyph = [&'static str; 7];

const BLANK: Glyph = [
    ".....", ".....", ".....", ".....", ".....", ".....", ".....",
];

fn glyph_for(c: char) -> Option<Glyph> {
    Some(match c {
        'A' => [
            ".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ],
        'B' => [
            "####.", "#...#", "#...#", "####.", "#...#", "#...#", "####.",
        ],
        'C' => [
            ".####", "#....", "#....", "#....", "#....", "#....", ".####",
        ],
        'D' => [
            "####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####.",
        ],
        'E' => [
            "#####", "#....", "#....", "####.", "#....", "#....", "#####",
        ],
        'F' => [
            "#####", "#....", "#....", "####.", "#....", "#....", "#....",
        ],
        'G' => [
            ".####", "#....", "#....", "#.###", "#...#", "#...#", ".###.",
        ],
        'H' => [
            "#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ],
        'I' => [
            "#####", "..#..", "..#..", "..#..", "..#..", "..#..", "#####",
        ],
        'J' => [
            "..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##..",
        ],
        'K' => [
            "#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#",
        ],
        'L' => [
            "#....", "#....", "#....", "#....", "#....", "#....", "#####",
        ],
        'M' => [
            "#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#",
        ],
        'N' => [
            "#...#", "##..#", "##..#", "#.#.#", "#..##", "#..##", "#...#",
        ],
        'O' => [
            ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ],
        'P' => [
            "####.", "#...#", "#...#", "####.", "#....", "#....", "#....",
        ],
        'Q' => [
            ".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#",
        ],
        'R' => [
            "####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#",
        ],
        'S' => [
            ".####", "#....", "#....", ".###.", "....#", "....#", "####.",
        ],
        'T' => [
            "#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#..",
        ],
        'U' => [
            "#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ],
        'V' => [
            "#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#..",
        ],
        'W' => [
            "#...#", "#...#", "#...#", "#.#.#", "#.#.#", "##.##", "#...#",
        ],
        'X' => [
            "#...#", ".#.#.", "..#..", "..#..", "..#..", ".#.#.", "#...#",
        ],
        'Y' => [
            "#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#..",
        ],
        'Z' => [
            "#####", "....#", "...#.", "..#..", ".#...", "#....", "#####",
        ],
        'a' => [
            ".....", ".....", ".###.", "....#", ".####", "#...#", ".####",
        ],
        'b' => [
            "#....", "#....", "####.", "#...#", "#...#", "#...#", "####.",
        ],
        'c' => [
            ".....", ".....", ".####", "#....", "#....", "#....", ".####",
        ],
        'd' => [
            "....#", "....#", ".####", "#...#", "#...#", "#...#", ".####",
        ],
        'e' => [
            ".....", ".....", ".###.", "#...#", "#####", "#....", ".###.",
        ],
        'f' => [
            "..##.", ".#...", "#####", ".#...", ".#...", ".#...", ".#...",
        ],
        'g' => [
            ".....", ".....", ".####", "#...#", ".####", "....#", ".###.",
        ],
        'h' => [
            "#....", "#....", "####.", "#...#", "#...#", "#...#", "#...#",
        ],
        'i' => [
            "..#..", ".....", ".##..", "..#..", "..#..", "..#..", ".###.",
        ],
        'j' => [
            "...#.", ".....", "..##.", "...#.", "...#.", "#..#.", ".##..",
        ],
        'k' => [
            "#....", "#....", "#..#.", "#.#..", "##...", "#.#..", "#..#.",
        ],
        'l' => [
            ".##..", "..#..", "..#..", "..#..", "..#..", "..#..", ".###.",
        ],
        'm' => [
            ".....", ".....", "##.#.", "#.#.#", "#.#.#", "#...#", "#...#",
        ],
        'n' => [
            ".....", ".....", "####.", "#...#", "#...#", "#...#", "#...#",
        ],
        'o' => [
            ".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###.",
        ],
        'p' => [
            ".....", ".....", "####.", "#...#", "####.", "#....", "#....",
        ],
        'q' => [
            ".....", ".....", ".####", "#...#", ".####", "....#", "....#",
        ],
        'r' => [
            ".....", ".....", "#.##.", "##..#", "#....", "#....", "#....",
        ],
        's' => [
            ".....", ".....", ".####", "#....", ".###.", "....#", "####.",
        ],
        't' => [
            ".#...", ".#...", "#####", ".#...", ".#...", ".#..#", "..##.",
        ],
        'u' => [
            ".....", ".....", "#...#", "#...#", "#...#", "#..##", ".##.#",
        ],
        'v' => [
            ".....", ".....", "#...#", "#...#", "#...#", ".#.#.", "..#..",
        ],
        'w' => [
            ".....", ".....", "#...#", "#...#", "#.#.#", "#.#.#", ".#.#.",
        ],
        'x' => [
            ".....", ".....", "#...#", ".#.#.", "..#..", ".#.#.", "#...#",
        ],
        'y' => [
            ".....", ".....", "#...#", "#...#", ".####", "....#", ".###.",
        ],
        'z' => [
            ".....", ".....", "#####", "...#.", "..#..", ".#...", "#####",
        ],
        '0' => [
            ".###.", "#..##", "#.#.#", "##..#", "#...#", "#...#", ".###.",
        ],
        '1' => [
            "..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###.",
        ],
        '2' => [
            ".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####",
        ],
        '3' => [
            "#####", "...#.", "..#..", "...#.", "....#", "#...#", ".###.",
        ],
        '4' => [
            "...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#.",
        ],
        '5' => [
            "#####", "#....", "####.", "....#", "....#", "#...#", ".###.",
        ],
        '6' => [
            "..#..", ".#...", "#....", "####.", "#...#", "#...#", ".###.",
        ],
        '7' => [
            "#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#...",
        ],
        '8' => [
            ".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###.",
        ],
        '9' => [
            ".###.", "#...#", "#...#", ".####", "....#", "...#.", "..#..",
        ],
        '.' => [
            ".....", ".....", ".....", ".....", ".....", ".##..", ".##..",
        ],
        ',' => [
            ".....", ".....", ".....", ".....", ".##..", ".##..", ".#...",
        ],
        '!' => [
            "..#..", "..#..", "..#..", "..#..", "..#..", ".....", "..#..",
        ],
        '?' => [
            ".###.", "#...#", "....#", "...#.", "..#..", ".....", "..#..",
        ],
        ':' => [
            ".....", ".##..", ".##..", ".....", ".##..", ".##..", ".....",
        ],
        ';' => [
            ".....", ".##..", ".##..", ".....", ".##..", ".##..", ".#...",
        ],
        '\'' => [
            "..#..", "..#..", ".#...", ".....", ".....", ".....", ".....",
        ],
        '"' => [
            ".#.#.", ".#.#.", ".#.#.", ".....", ".....", ".....", ".....",
        ],
        '-' => [
            ".....", ".....", ".....", "#####", ".....", ".....", ".....",
        ],
        '(' => [
            "...#.", "..#..", ".#...", ".#...", ".#...", "..#..", "...#.",
        ],
        ')' => [
            ".#...", "..#..", "...#.", "...#.", "...#.", "..#..", ".#...",
        ],
        '/' => [
            "....#", "....#", "...#.", "..#..", ".#...", "#....", "#....",
        ],
        '%' => [
            "##..#", "##.#.", "....#", "...#.", "..#..", ".#...", "#..##",
        ],
        '+' => [
            ".....", "..#..", "..#..", "#####", "..#..", "..#..", ".....",
        ],
        '=' => [
            ".....", ".....", "#####", ".....", "#####", ".....", ".....",
        ],
        '*' => [
            ".....", "#.#.#", ".###.", "#####", ".###.", "#.#.#", ".....",
        ],
        '&' => [
            ".##..", "#..#.", "#.#..", ".#...", "#.#.#", "#..#.", ".##.#",
        ],
        '@' => [
            ".###.", "#...#", "#.###", "#.#.#", "#.###", "#....", ".###.",
        ],
        '#' => [
            ".#.#.", ".#.#.", "#####", ".#.#.", "#####", ".#.#.", ".#.#.",
        ],
        ' ' => BLANK,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Accent {
    Acute,
    Grave,
    Circumflex,
    Tilde,
    Diaeresis,
    Cedilla,
}

/// Decompõe caractere acentuado em (base, acento). Sem acento: (c, None).
fn decompose(c: char) -> (char, Option<Accent>) {
    use Accent::*;
    let (base, accent) = match c {
        'á' => ('a', Acute),
        'à' => ('a', Grave),
        'â' => ('a', Circumflex),
        'ã' => ('a', Tilde),
        'ä' => ('a', Diaeresis),
        'é' => ('e', Acute),
        'è' => ('e', Grave),
        'ê' => ('e', Circumflex),
        'ë' => ('e', Diaeresis),
        'í' => ('i', Acute),
        'ì' => ('i', Grave),
        'î' => ('i', Circumflex),
        'ï' => ('i', Diaeresis),
        'ó' => ('o', Acute),
        'ò' => ('o', Grave),
        'ô' => ('o', Circumflex),
        'õ' => ('o', Tilde),
        'ö' => ('o', Diaeresis),
        'ú' => ('u', Acute),
        'ù' => ('u', Grave),
        'û' => ('u', Circumflex),
        'ü' => ('u', Diaeresis),
        'ç' => ('c', Cedilla),
        'Á' => ('A', Acute),
        'À' => ('A', Grave),
        'Â' => ('A', Circumflex),
        'Ã' => ('A', Tilde),
        'Ä' => ('A', Diaeresis),
        'É' => ('E', Acute),
        'È' => ('E', Grave),
        'Ê' => ('E', Circumflex),
        'Ë' => ('E', Diaeresis),
        'Í' => ('I', Acute),
        'Ì' => ('I', Grave),
        'Î' => ('I', Circumflex),
        'Ï' => ('I', Diaeresis),
        'Ó' => ('O', Acute),
        'Ò' => ('O', Grave),
        'Ô' => ('O', Circumflex),
        'Õ' => ('O', Tilde),
        'Ö' => ('O', Diaeresis),
        'Ú' => ('U', Acute),
        'Ù' => ('U', Grave),
        'Û' => ('U', Circumflex),
        'Ü' => ('U', Diaeresis),
        'Ç' => ('C', Cedilla),
        '–' | '—' => ('-', Acute), // travessão vira hífen (acento ignorado abaixo)
        '“' | '”' => ('"', Acute),
        '‘' | '’' => ('\'', Acute),
        _ => return (c, None),
    };
    // Pontuação tipográfica mapeada não leva acento.
    if matches!(c, '–' | '—' | '“' | '”' | '‘' | '’') {
        (base, None)
    } else {
        (base, Some(accent))
    }
}

/// Pixels (coluna, linha) do acento num espaço de 5 colunas; linhas negativas
/// ficam acima do glifo, linha 7+ abaixo (cedilha).
fn accent_pixels(accent: Accent, lowercase: bool) -> &'static [(i32, i32)] {
    // Minúsculas têm corpo mais baixo: o acento desce 2 linhas.
    let _ = lowercase;
    match accent {
        Accent::Acute => &[(3, -2), (2, -1)],
        Accent::Grave => &[(1, -2), (2, -1)],
        Accent::Circumflex => &[(1, -1), (2, -2), (3, -1)],
        Accent::Tilde => &[(0, -1), (1, -2), (2, -1), (3, -2), (4, -1)],
        Accent::Diaeresis => &[(1, -2), (3, -2)],
        Accent::Cedilla => &[(2, 7), (2, 8), (1, 8)],
    }
}

/// Quebra o texto em linhas de no máximo `max_chars` caracteres, respeitando
/// palavras; palavra maior que a linha é cortada.
pub fn wrap_subtitle_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let mut rest = word;
        loop {
            let cur_len = current.chars().count();
            let word_len = rest.chars().count();
            if cur_len == 0 {
                if word_len <= max_chars {
                    current.push_str(rest);
                    break;
                }
                // Palavra gigante: corta no limite da linha.
                let cut: String = rest.chars().take(max_chars).collect();
                let cut_bytes = cut.len();
                lines.push(cut);
                rest = &rest[cut_bytes..];
            } else if cur_len + 1 + word_len <= max_chars {
                current.push(' ');
                current.push_str(rest);
                break;
            } else {
                lines.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn to_paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

/// Desenha a caixa de legenda com o texto centralizado, quebra de linha e
/// margem segura inferior. Deve ser chamada depois do zoom da câmera para a
/// legenda nunca ser cortada.
pub fn draw_subtitle(pixmap: &mut Pixmap, width: f32, height: f32, text: &str) {
    let text = text.trim();
    if text.is_empty() || width < 80.0 || height < 80.0 {
        return;
    }
    // Tamanho do "pixel" da fonte: ~4px em 720p (glifo 20x28), escala com a altura.
    let px = (height * 0.0056).clamp(2.0, 5.0);
    let advance = 6.0 * px; // 5 colunas + 1 de respiro
    let line_h = 9.0 * px; // 7 linhas + respiro (acento/cedilha cabem)
    let pad_x = 8.0 * px;
    let pad_y = 4.0 * px;

    // Caixa do tamanho da fala (bug 8): fala curta, caixa curta —
    // nada de barra larga cobrindo a rua à toa. A largura máxima
    // continua com margem segura dos dois lados.
    let max_bar_w = (width * 0.78).min(1020.0);
    let max_chars = (((max_bar_w - pad_x * 2.0) / advance).floor() as usize).max(4);
    let lines = wrap_subtitle_text(text, max_chars);
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
    let bar_w = (longest * advance + pad_x * 2.0).clamp(120.0, max_bar_w);
    let bar_h = pad_y * 2.0 + lines.len() as f32 * line_h;
    let bar_x = (width - bar_w) * 0.5;
    let bottom_margin = (height * 0.045).max(18.0);
    let bar_y = (height - bottom_margin - bar_h).max(4.0);

    // Caixa
    if let Some(rect) = tiny_skia::Rect::from_xywh(bar_x, bar_y, bar_w, bar_h) {
        let mut pb = PathBuilder::new();
        pb.push_rect(rect);
        if let Some(path) = pb.finish() {
            pixmap.fill_path(
                &path,
                &to_paint(Color::rgba(8, 12, 26, 222)),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pixmap.stroke_path(
                &path,
                &to_paint(Color::rgba(120, 190, 255, 225)),
                &Stroke {
                    width: (px * 0.6).max(1.5),
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }

    // Texto: sombra deslocada + frente clara, um PathBuilder por camada.
    for (dx, dy, color) in [
        (px * 0.45, px * 0.45, Color::rgba(0, 0, 0, 235)),
        (0.0, 0.0, Color::rgba(255, 246, 220, 255)),
    ] {
        let mut pb = PathBuilder::new();
        for (li, line) in lines.iter().enumerate() {
            let line_w = line.chars().count() as f32 * advance - px;
            let start_x = bar_x + (bar_w - line_w) * 0.5 + dx;
            // +2px de folga no topo para o acento não colar na borda da caixa.
            let start_y = bar_y + pad_y + li as f32 * line_h + 2.0 * px + dy;
            for (ci, ch) in line.chars().enumerate() {
                let (base, accent) = decompose(ch);
                let glyph = glyph_for(base).unwrap_or_else(|| glyph_for('?').unwrap());
                let gx = start_x + ci as f32 * advance;
                for (row, row_str) in glyph.iter().enumerate() {
                    for (col, mark) in row_str.chars().enumerate() {
                        if mark == '#' {
                            if let Some(r) = tiny_skia::Rect::from_xywh(
                                gx + col as f32 * px,
                                start_y + row as f32 * px,
                                px,
                                px,
                            ) {
                                pb.push_rect(r);
                            }
                        }
                    }
                }
                if let Some(accent) = accent {
                    for &(col, row) in accent_pixels(accent, base.is_lowercase()) {
                        if let Some(r) = tiny_skia::Rect::from_xywh(
                            gx + col as f32 * px,
                            start_y + row as f32 * px,
                            px,
                            px,
                        ) {
                            pb.push_rect(r);
                        }
                    }
                }
            }
        }
        if let Some(path) = pb.finish() {
            pixmap.fill_path(
                &path,
                &to_paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wrap_subtitle_text_respects_limit_and_words() {
        let lines = wrap_subtitle_text("Agora vamos ver o poder real de verdade", 18);
        assert!(lines.len() >= 2);
        assert!(lines.iter().all(|l| l.chars().count() <= 18));
        assert_eq!(lines.join(" "), "Agora vamos ver o poder real de verdade");
        // Palavra maior que a linha é cortada sem travar.
        let lines = wrap_subtitle_text("supercalifragilistico", 8);
        assert!(lines.iter().all(|l| l.chars().count() <= 8));
        assert_eq!(lines.concat(), "supercalifragilistico");
    }

    #[test]
    fn test_caixa_de_legenda_tem_o_tamanho_da_fala() {
        // Conta pixels da caixa (azul-marinho) numa linha do meio da
        // caixa: fala curta ocupa bem menos largura que fala longa.
        let box_width = |text: &str| {
            let mut pm = Pixmap::new(1280, 720).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(200, 200, 200, 255));
            draw_subtitle(&mut pm, 1280.0, 720.0, text);
            let mut widest = 0usize;
            for y in 600..720u32 {
                let row = (0..1280u32)
                    .filter(|&x| {
                        let p = pm.pixel(x, y).unwrap();
                        p.red() < 40 && p.blue() > 15 && p.blue() < 60
                    })
                    .count();
                widest = widest.max(row);
            }
            widest
        };
        let curta = box_width("Oi!");
        let longa = box_width("Agora a gente vai ver o motor inteiro funcionando de verdade!");
        assert!(
            curta > 80 && curta < 420,
            "caixa curta larga demais: {curta}"
        );
        assert!(longa > curta * 2, "caixa longa {longa} vs curta {curta}");
    }

    #[test]
    fn test_subtitle_glyphs_cover_pt_br_accents() {
        for c in "áàâãéêíóôõúüçÁÀÂÃÉÊÍÓÔÕÚÜÇ".chars() {
            let (base, accent) = decompose(c);
            assert!(accent.is_some(), "{c} deveria ter acento");
            assert!(glyph_for(base).is_some(), "base de {c} sem glifo");
        }
        for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,!?".chars() {
            assert!(glyph_for(c).is_some(), "{c} sem glifo");
        }
    }
}
