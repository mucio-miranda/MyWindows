//! Onde a ilha cabe no topo de um app: o trecho liso da barra de título, sem abas, botões ou texto.
use crate::behind;
use windows::Win32::Foundation::RECT;

/// Altura da faixa lida no topo da tela, em pontos. É também a altura da ilha encaixada.
pub const STRIP: f64 = 30.0;
/// Sobra de cada lado, para ainda dar para puxar a janela do app por ali. Em trecho curto, só um respiro.
fn gap(length: f64) -> f64 { if length > 260.0 { 26.0 } else { 12.0 } }
/// Menor largura livre: a do mascote sozinho.
const LEAST: f64 = 50.0;

/// Centro, em pixels da tela, e largura livre, em pontos.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fit { pub center: i32, pub room: f64 }

/// Trechos em que nada muda de cima a baixo nem de uma coluna para a outra. Aceita um degradê leve.
fn flats(pixels: &[u8], w: usize) -> Vec<(usize, usize)> {
    let h = pixels.len() / 4 / w;
    let at = |x: usize, y: usize| &pixels[(y * w + x) * 4..][..3];
    let near = |a: &[u8], b: &[u8], by: u8| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= by);
    let (mut all, mut from) = (Vec::new(), None::<usize>);
    for x in 0..w {
        let one = at(x, h / 2);
        let flat = (0..h).all(|y| near(at(x, y), one, 10));
        let goes = from.is_some_and(|f| near(one, at(x - 1, h / 2), 5) && near(one, at(f, h / 2), 40));
        if flat && goes { continue }
        if let Some(f) = from { all.push((f, x)) }
        from = flat.then_some(x);
    }
    if let Some(f) = from { all.push((f, w)) }
    all
}

/// O trecho mais perto de `want` em que ela cabe inteira ou, se não houver, o maior.
/// Quem já está encaixado só sai do lugar se ele deixar de servir.
fn choose(runs: &[(usize, usize)], want: i32, full: f64, k: f64, now: Option<Fit>) -> Option<Fit> {
    let free: Vec<(f64, f64)> = runs.iter().map(|r| { let g = gap((r.1 - r.0) as f64 / k) * k; (r.0 as f64 + g, r.1 as f64 - g) }).filter(|r| r.1 - r.0 >= LEAST * k).collect();
    let fit = |r: &(f64, f64)| {
        let half = (r.1 - r.0).min(full * k) / 2.0;
        Fit { center: (want as f64).clamp(r.0 + half, r.1 - half).round() as i32, room: half * 2.0 / k }
    };
    let best = free.iter().map(fit).max_by(|a, b| a.room.total_cmp(&b.room).then((b.center - want).abs().cmp(&(a.center - want).abs())))?;
    let stays = now.filter(|n| {
        let (half, give) = (n.room * k / 2.0, if n.room > 200.0 { 13.0 } else { 6.0 } * k);
        // Tolerância: uma aba que cresce um pouco não faz a ilha andar.
        free.iter().any(|r| n.center as f64 - half >= r.0 - give && n.center as f64 + half <= r.1 + give)
    });
    Some(stays.filter(|n| best.room < n.room + 40.0).unwrap_or(best))
}

/// Lê a faixa do topo da tela. As nossas janelas não aparecem nela.
pub fn find(screen: RECT, want: i32, full: f64, k: f64, now: Option<Fit>) -> Option<Fit> {
    let (w, h) = (screen.right - screen.left, (STRIP * k) as i32 - 2);
    // As duas primeiras linhas podem ser a borda da janela.
    let pixels = behind::pixels(screen.left, screen.top + 2, w, h, w, h)?;
    let now = now.map(|n| Fit { center: n.center - screen.left, ..n });
    choose(&flats(&pixels, w as usize), want - screen.left, full, k, now).map(|f| Fit { center: f.center + screen.left, ..f })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_plain_part_of_a_title_bar() {
        // Abas até 300, liso até 900, botões depois.
        let (w, h) = (1000, 28);
        let mut p = vec![40u8; w * h * 4];
        for y in 0..h { for x in (0..300).chain(900..1000) { if (x / 7 + y / 5) % 2 == 0 { p[(y * w + x) * 4] = 200 } } }
        let runs = flats(&p, w);
        let long = runs.iter().max_by_key(|r| r.1 - r.0).unwrap();
        assert!(long.0 <= 301 && long.0 >= 294 && long.1 >= 895 && long.1 <= 906, "{long:?}");
    }

    #[test]
    fn prefers_room_then_the_chosen_place_and_stays_put() {
        let one = choose(&[(0, 200), (300, 1300), (1400, 2500)], 1200, 400.0, 1.0, None).unwrap();
        assert_eq!(one, Fit { center: 1074, room: 400.0 });
        // Uma aba que cresce pouco não a move; uma que toma o lugar dela, sim.
        assert_eq!(choose(&[(850, 1300)], 1200, 400.0, 1.0, Some(one)), Some(one));
        assert_eq!(choose(&[(950, 1300)], 1200, 400.0, 1.0, Some(one)), Some(Fit { center: 1125, room: 298.0 }));
        assert_eq!(choose(&[(0, 60)], 1200, 400.0, 1.0, None), None);
        // Muitas abas: sobra um vão antes dos botões da janela, e o mascote cabe nele.
        assert_eq!(choose(&[(100, 160), (2355, 2435)], 1280, 400.0, 1.0, None), Some(Fit { center: 2395, room: 56.0 }));
    }
}
