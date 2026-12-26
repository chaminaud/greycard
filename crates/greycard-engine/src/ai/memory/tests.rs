use super::*;
use crate::ai::test_support::GIB;

/// What runs here: the remove's two models want WebGPU, 16-bit
/// floats, and a card that holds them, in the fill's own words; one
/// Subject file of the two; and nothing at all with ONNX Runtime
/// off.
#[test]
fn here_says_what_never_runs_and_why() {
    use greycard_ai::{DENOISE_FAST, SUBJECT, SUBJECT_WEBGPU};
    let cpu = Here::default();
    let gpu = Here {
        webgpu: true,
        f16: Some((true, "a card".into())),
        card: Some((16 << 30, "a card".into())),
        ..Here::default()
    };
    for m in [&REMOVE, &REMOVE_FAST, &SUBJECT_WEBGPU] {
        let why = cpu.why_not(m);
        if m.id == SUBJECT_WEBGPU.id {
            assert_eq!(why, Some(NeverHere::OtherSubject(false)));
        } else {
            assert_eq!(why, Some(NeverHere::NoWebGpu), "{}", m.id);
        }
        assert_eq!(gpu.why_not(m), None, "{}", m.id);
    }
    assert_eq!(
        NeverHere::NoWebGpu.words(),
        FillHaves::default()
            .why_not(FillChoice::Best)
            .unwrap()
            .words()
    );
    assert_eq!(
        NeverHere::OtherSubject(false).short(),
        "the original runs here"
    );
    assert_eq!(cpu.why_not(&SUBJECT), None);
    assert_eq!(gpu.why_not(&SUBJECT), Some(NeverHere::OtherSubject(true)));
    for m in [&SKY, &SAM, &SAM3, &DENOISE_FAST, &greycard_ai::FILL] {
        assert_eq!(cpu.why_not(m), None, "{}", m.id);
        assert_eq!(gpu.why_not(m), None, "{}", m.id);
    }
    let pascal = Here {
        f16: Some((false, "GTX 1080".into())),
        ..gpu.clone()
    };
    let why = pascal.why_not(&REMOVE_FAST).unwrap();
    assert_eq!(
        why.words(),
        remove_f16_refusal(Some(&(false, "GTX 1080".into()))).unwrap()
    );
    assert_eq!(why.short(), "no 16-bit floats in shaders");
    assert_eq!(pascal.why_not(&SKY), None);
    // A card smaller than the smallest removal's need, as `room`
    // refuses it; one unknown (unified memory) is not a reason.
    let small = Here {
        card: Some((6 << 30, "RTX 2060".into())),
        ..gpu.clone()
    };
    let why = small.why_not(&REMOVE).unwrap();
    assert_eq!(
        why,
        NeverHere::ShortCard("RTX 2060".into(), 6 << 30, remove_needs(512, false))
    );
    assert!(
        why.words().starts_with("RTX 2060 has 6.0 GiB")
            && why.words().ends_with("; this card is too small for it"),
        "{}",
        why.words()
    );
    assert!(why.short().starts_with("needs ") && !why.short().contains("RTX"));
    let unified = Here {
        card: None,
        ..gpu.clone()
    };
    assert_eq!(unified.why_not(&REMOVE), None);
    let off = Here {
        off: Some("this processor has no AVX2".into()),
        ..gpu
    };
    for m in greycard_ai::MODELS {
        assert_eq!(
            off.why_not(m),
            Some(NeverHere::Off("this processor has no AVX2".into()))
        );
    }
    // Anywhere but a Mac, nothing is warmed.
    if !cfg!(target_os = "macos") {
        warm_core_ml(&Store::at("/nonexistent"), &SKY);
    }
}

/// A removal is begun only with the card's peak and the margin
/// free, less the UNet's weights when it is held already.
#[test]
fn a_removal_needs_its_peak_free() {
    const GIB: u64 = 1 << 30;
    assert!(short_of_memory("the card", 6 * GIB, None, 512, false).is_some());
    assert!(short_of_memory("the card", 7 * GIB, None, 512, false).is_none());
    assert!(short_of_memory("the card", 7 * GIB, None, 1024, false).is_some());
    assert!(short_of_memory("the card", 8 * GIB, None, 1024, false).is_none());
    assert!(short_of_memory("the card", 2 * GIB, None, 512, true).is_some());
    assert!(short_of_memory("the card", 3 * GIB, None, 512, true).is_none());
    assert!(short_of_memory("the card", 5 * GIB, None, 1024, true).is_some());
    assert!(short_of_memory("the card", 6 * GIB, None, 1024, true).is_none());
    let why = short_of_memory("the card", 3 * GIB, None, 1024, false).unwrap();
    assert_eq!(
        why,
        "the card has 3.0 GiB free, short of the 7.1 GiB a removal at 1024 needs; another program may be using it"
    );
}

/// Issue 142's 8 GB laptop card offers 7.0 GiB at most: a removal
/// at 1024 (7.1) is past it, and the card is said too small, not
/// another program's. One the card could hold, or a card whose
/// offer is not known, keeps the words it had.
#[test]
fn a_removal_past_what_the_card_offers_says_the_card_is_too_small() {
    const GIB: u64 = 1 << 30;
    let said = |offer, size| short_of_memory("the card", 6 * GIB, offer, size, false).unwrap();
    assert_eq!(
        said(Some(7 * GIB), 1024),
        "the card has 6.0 GiB free, short of the 7.1 GiB a removal at 1024 needs; this card is too small for a fill this large"
    );
    let busy = "the card has 6.0 GiB free, short of the 7.1 GiB a removal at 1024 needs; another program may be using it";
    assert_eq!(said(Some(8 * GIB), 1024), busy);
    assert_eq!(said(None, 1024), busy);
    // At 512, the least, it is the card that is too small.
    assert_eq!(
        said(Some(6 * GIB), 512),
        "the card has 6.0 GiB free, short of the 6.3 GiB a removal at 512 needs; this card is too small for it"
    );
}

/// An offer under 80% of the card's whole heap is another program's
/// hold from before our first read, not the card's size: a 16 GiB
/// card offering 5.5 keeps the old words for a removal at 512 (6.3);
/// issue 142's card, 7.0 of 8.0, is too small at 1024; a heap not
/// known keeps the old words.
#[test]
fn a_low_offer_beside_a_large_heap_is_not_the_cards_size() {
    const GIB: u64 = 1 << 30;
    let offer = |o: u64, heap| offer_as_size(Some(o), heap);
    let said = |offer, size| short_of_memory("the card", 5 * GIB, offer, size, false).unwrap();
    let busy = "another program may be using it";
    assert!(said(offer(55 * GIB / 10, Some(16 * GIB)), 512).ends_with(busy));
    assert!(said(offer(7 * GIB, Some(8 * GIB)), 1024).ends_with("too small for a fill this large"));
    assert!(said(offer(55 * GIB / 10, None), 512).ends_with(busy));
    assert_eq!(offer(8 * GIB, Some(10 * GIB)), Some(8 * GIB));
    assert_eq!(offer(8 * GIB - 1, Some(10 * GIB)), None);
}

/// With its UNet held a removal at 1024 needs less of the card free
/// (5.7), but a card offering 7.0 can never run it cold (7.1): too
/// small all the same, the refusal itself as it was.
#[test]
fn a_held_unet_does_not_hide_a_card_too_small() {
    const GIB: u64 = 1 << 30;
    let why = short_of_memory("the card", 5 * GIB, Some(7 * GIB), 1024, true).unwrap();
    assert!(
        why.ends_with("; this card is too small for a fill this large"),
        "{why}"
    );
    assert!(short_of_memory("the card", 6 * GIB, Some(7 * GIB), 1024, true).is_none());
}

/// Where 512 is past the offer too, a smaller window would not run
/// either: the card is too small for it, not for a fill this large.
#[test]
fn a_fill_this_large_only_where_a_smaller_one_fits() {
    const GIB: u64 = 1 << 30;
    let why = short_of_memory("the card", 5 * GIB, Some(6 * GIB), 1024, false).unwrap();
    assert!(why.ends_with("; this card is too small for it"), "{why}");
}

/// The learned denoiser's need follows its tile, measured at 256,
/// 384, 512, and 1024 and past 1024 by the tile's area; a learned
/// mask's is one figure.
#[test]
fn the_denoiser_and_the_masks_need_their_peaks_free() {
    const GIB: u64 = 1 << 30;
    assert!(denoise_needs(256) < denoise_needs(384));
    assert!(denoise_needs(384) < denoise_needs(512));
    assert_eq!(denoise_needs(500), denoise_needs(512));
    // The 4 GB card's 1.8 GiB: short at 512, room at 384.
    assert!(short_of("c", 18 * GIB / 10, denoise_needs(512), "d", None).is_some());
    assert!(short_of("c", 18 * GIB / 10, denoise_needs(384), "d", None).is_none());
    assert!(short_of("c", 2 * GIB, denoise_needs(512), "d", None).is_none());
    assert!(short_of("c", 4 * GIB, denoise_needs(1024), "d", None).is_some());
    assert!(short_of("c", 5 * GIB, denoise_needs(1024), "d", None).is_none());
    assert!(denoise_needs(2048) > 4 * denoise_needs(1024) - 4 * CARD_MARGIN);
    assert!(short_of("c", 4 * GIB, mask_needs(MaskModel::People), "m", None).is_some());
    assert!(short_of("c", 2 * GIB, mask_needs(MaskModel::Sky), "m", None).is_none());
    assert!(short_of("c", 5 * GIB, mask_needs(MaskModel::People), "m", None).is_none());
    assert!(short_of("c", 6 * GIB, mask_needs(MaskModel::Subject), "m", None).is_some());
    // The Depth model's 1.9 GiB, rounded up, and the margin.
    assert!(short_of("c", 24 * GIB / 10, mask_needs(MaskModel::Depth), "m", None).is_some());
    assert!(short_of("c", 3 * GIB, mask_needs(MaskModel::Depth), "m", None).is_none());
    let why = short_of(
        "the card",
        GIB,
        denoise_needs(1024),
        "the learned denoiser",
        None,
    )
    .unwrap();
    assert!(
        why.starts_with("the card has 1.0 GiB free, short of the 4.3 GiB"),
        "{why}"
    );
}

/// A short's figures are said to a tenth in the log, or to a
/// hundredth where a tenth would round away what is compared.
#[test]
fn a_shorts_figures_are_what_is_compared() {
    assert_eq!(gib_said(denoise_needs(512)), "1.95");
    assert_eq!(gib_said(remove_needs(1024, false)), "7.1");
    assert_eq!(gib_said(GIB), "1.0");
    assert_eq!(gib_said(18 * GIB / 10), "1.8");
}

/// Who holds the rest of a short: the card's size where the run is
/// past it. Else what other programs hold is about the heap less the
/// budget: another program where free and that would cover the need,
/// greycard's own where not, and the old words where the budget says
/// nothing of the others (not known, or past the heap).
#[test]
fn a_short_is_said_of_whoever_holds_the_rest() {
    let need = remove_needs(512, false);
    let (free, card) = (6 * GIB, Some(8 * GIB));
    assert_eq!(
        holder(Some("it"), need, free, Some(7 * GIB), card),
        Holder::Small("it")
    );
    // Others hold 1.0 GiB of the 8: closing them would cover 6.3.
    assert_eq!(holder(None, need, free, Some(7 * GIB), card), Holder::Other);
    // Others hold 0.2: 6.2 would not; the rest is greycard's own.
    assert_eq!(
        holder(None, need, free, Some(78 * GIB / 10), card),
        Holder::Editor
    );
    // Met to the byte, closing them covers it.
    assert_eq!(
        holder(None, need, need - 2 * GIB, Some(6 * GIB), card),
        Holder::Other
    );
    assert_eq!(holder(None, need, free, None, card), Holder::Other);
    assert_eq!(holder(None, need, free, Some(7 * GIB), None), Holder::Other);
    assert_eq!(
        holder(None, need, free, Some(9 * GIB), card),
        Holder::Other,
        "a budget past the heap is not this process's"
    );
    let said = |by| short_by("c", 62 * GIB / 10, need, "a removal at 512", by).unwrap();
    assert!(said(Holder::Editor).ends_with("; greycard holds the rest"));
    assert!(said(Holder::Other).ends_with("; another program may be using it"));
    assert!(said(Holder::Small("it")).ends_with("; this card is too small for it"));
    assert_eq!(
        short_of("c", 62 * GIB / 10, need, "a removal at 512", None).unwrap(),
        said(Holder::Other)
    );
}
