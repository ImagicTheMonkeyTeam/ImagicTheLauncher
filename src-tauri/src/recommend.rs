use serde::Serialize;
use std::collections::BTreeMap;

use crate::lab::Estimate;
use crate::portwatch::{Build, Vendor};

/// At most one port recommended for this PC, with the reason behind each criterion.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub id: String,
    pub name: String,
    pub reasons: Vec<String>,
}

pub struct Pc {
    pub vendor: Vendor,
    pub vram_gb: Option<f64>,
    pub ram_gb: Option<f64>,
}

fn num(v: f64, places: usize) -> String {
    crate::i18n::decimal(format!("{v:.places$}"))
}

// An estimate under this many FPS makes a port a poor first choice, even with a high score.
const MIN_FPS: f64 = 20.0;

/// Among the ports the launcher installs that fit the PC (brand, video memory, RAM), playable,
/// not retired and without a suspicious score: the best PortWatch score (the faster one on a tie),
/// skipping those under 20 FPS on this PC, or on its brand of card, while another one is above.
pub fn recommend(builds: &[Build], installable: impl Fn(&str) -> bool, pc: &Pc, estimates: &BTreeMap<String, Estimate>) -> Option<Pick> {
    let mut fit: Vec<&Build> = builds
        .iter()
        .filter(|b| installable(&b.id) && !b.retired && !b.burst && b.score.is_some() && b.fits(pc.vendor, pc.vram_gb, pc.ram_gb))
        .collect();
    // The estimate for this PC, or the FPS reported for its brand of card.
    let fps = |b: &Build| estimates.get(&b.id).map(|e| e.fps).or_else(|| b.fps_for(pc.vendor));
    fit.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then(fps(b).partial_cmp(&fps(a)).unwrap_or(std::cmp::Ordering::Equal)));
    let fast = |b: &&&Build| fps(b).is_none_or(|v| v >= MIN_FPS);
    let best = fit.iter().find(fast).or(fit.first())?;
    let mut reasons = vec![tr!("Nota {score} no PortWatch, a maior entre os ports que cabem no seu PC.", score = num(best.score.unwrap_or(0.0), 1))];
    match (estimates.get(&best.id), best.fps_for(pc.vendor)) {
        (Some(e), _) => reasons.push(tr!("Quanto vou rodar: ≈ {fps} FPS (provável de {low} a {high}), por {reports} relatos ({basis}). Estimativa, não garantia.", fps = num(e.fps, 0), low = num(e.low, 0), high = num(e.high, 0), reports = e.reports, basis = e.basis)),
        (None, Some(fps)) => reasons.push(tr!("FPS relatado no PortWatch para a sua marca de placa: {fps}.", fps = num(fps, 0))),
        _ => {}
    }
    if let Some(works) = best.works {
        let share = num(works * 100.0, 0);
        reasons.push(match best.crashes_per_hour {
            Some(c) => tr!("O que funciona: {share}% na nota dos testers, {crashes} quedas por hora.", share = share, crashes = num(c, 2)),
            None => tr!("O que funciona: {share}% na nota dos testers.", share = share),
        });
    }
    if let (Some(need), Some(have)) = (best.vram_gb, pc.vram_gb) {
        reasons.push(tr!("Pede {need} GB de memória de vídeo; a sua placa tem {have} GB.", need = num(need, 0), have = num(have.round(), 0)));
    }
    Some(Pick { id: best.id.clone(), name: best.name.clone(), reasons })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/community.json");

    fn estimate(fps: f64) -> Estimate {
        Estimate { fps, low: fps - 5.0, high: fps + 5.0, reports: 12, basis: "PCs com a mesma placa".into(), vram_out: 0, vram_of: 0 }
    }

    #[test]
    fn best_score_that_fits_with_reasons() {
        let catalog = crate::portwatch::parse(FIXTURE).unwrap();
        let pc = Pc { vendor: Vendor::Nvidia, vram_gb: Some(12.0), ram_gb: Some(32.0) };
        let all = |_: &str| true;
        let top = recommend(&catalog.builds, all, &pc, &BTreeMap::new()).unwrap();
        let fit: Vec<&Build> = catalog.builds.iter().filter(|b| !b.retired && !b.burst && b.score.is_some() && b.fits(pc.vendor, pc.vram_gb, pc.ram_gb)).collect();
        let max = fit.iter().filter_map(|b| b.score).fold(0.0, f64::max);
        assert_eq!(catalog.build(&top.id).unwrap().score, Some(max));
        assert!(top.reasons[0].starts_with("Nota ") && top.reasons[0].contains(','), "{:?}", top.reasons);
        assert!(top.reasons.iter().any(|r| r.starts_with("FPS relatado")), "no estimate: falls back to the brand's FPS");

        let slow: BTreeMap<String, Estimate> = [(top.id.clone(), estimate(12.0))].into();
        let other = recommend(&catalog.builds, all, &pc, &slow).unwrap();
        assert_ne!(other.id, top.id, "a port estimated under 20 FPS gives way");

        let fast: BTreeMap<String, Estimate> = [(top.id.clone(), estimate(41.0))].into();
        let again = recommend(&catalog.builds, all, &pc, &fast).unwrap();
        assert_eq!(again.id, top.id);
        assert!(again.reasons[1].contains("≈ 41 FPS") && again.reasons[1].contains("(PCs com a mesma placa)"), "{:?}", again.reasons);

        // Same score: the faster one. Slow on this brand of card: another one takes its place.
        let like = |id: &str, score: f64, fps: f64| {
            let mut b = catalog.build(&top.id).unwrap().clone();
            (b.id, b.score) = (id.into(), Some(score));
            b.nvidia = b.nvidia.map(|mut v| { v.fps = Some(fps); v });
            b
        };
        let pick = |builds: &[Build]| recommend(builds, all, &pc, &BTreeMap::new()).unwrap().id;
        assert_eq!(pick(&[like("a", 30.0, 25.0), like("b", 30.0, 32.0)]), "b");
        assert_eq!(pick(&[like("a", 90.0, 11.0), like("b", 30.0, 32.0)]), "b");
        assert_eq!(pick(&[like("a", 90.0, 11.0), like("b", 30.0, 12.0)]), "a", "nothing better: the best score stays");

        assert_eq!(recommend(&catalog.builds, |id| id == "vodka", &pc, &BTreeMap::new()).map(|p| p.id), Some("vodka".into()));
        assert_eq!(recommend(&catalog.builds, |_| false, &pc, &BTreeMap::new()), None);
        let tiny = Pc { vendor: Vendor::Nvidia, vram_gb: Some(1.0), ram_gb: Some(2.0) };
        assert_eq!(recommend(&catalog.builds, |id| id == "vodka", &tiny, &BTreeMap::new()), None, "VODKA asks for 11 GB of video memory");
        // One rule: a pick never says it fits and then that the card has less than asked.
        let rx580 = Pc { vendor: Vendor::Amd, vram_gb: Some(7.9), ram_gb: Some(32.0) };
        if let Some(p) = recommend(&catalog.builds, all, &rx580, &BTreeMap::new()) {
            let need = catalog.build(&p.id).unwrap().vram_gb.unwrap_or(0.0);
            assert!(need <= 8.0, "{} asks for {need} GB", p.id);
        }
        let b = catalog.builds.iter().find(|b| b.vram_gb.is_some_and(|v| v > 8.0) && b.playable).unwrap();
        assert!(!b.fits(Vendor::Unknown, Some(7.9), Some(64.0)), "9 GB does not fit an 8 GB card");
        // Just over the card's GB count: the old "+1 GB" rule let it through and then said the card had less.
        let mut tight = b.clone();
        tight.vram_gb = Some(8.6);
        assert!(!tight.fits(Vendor::Unknown, Some(7.9), Some(64.0)), "8.6 GB is more than an 8 GB card");
        assert!(tight.fits(Vendor::Unknown, Some(8.6), Some(64.0)));
        let picked = recommend(&[tight.clone()], |_| true, &Pc { vendor: Vendor::Unknown, vram_gb: Some(7.9), ram_gb: Some(64.0) }, &BTreeMap::new());
        assert_eq!(picked, None, "never recommended to an 8 GB card");
        let (shown, note) = tight.fit_note(Vendor::Unknown, Some(7.9), Some(64.0));
        assert!(shown && note.unwrap().starts_with("No limite: pede 8,6 GB"), "the ranking shows it, saying it only just fits");
        tight.vram_gb = Some(11.0);
        let (shown, note) = tight.fit_note(Vendor::Unknown, Some(7.9), Some(64.0));
        assert!(!shown && note.as_deref() == Some("Pede 11 GB de memória de vídeo; o seu PC tem 8 GB."), "{note:?}");
        assert!(crate::lab::match_card("AMD Radeon RX 580 Series", Some(8.0), ["RX 580", "RX 5700"]).as_deref() == Some("RX 580"));
    }
}
