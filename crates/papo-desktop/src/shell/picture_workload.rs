use super::*;
use rune::ImageCache;
use std::sync::Arc;
use std::time::Instant;

fn avatar_bytes(index: usize) -> Arc<[u8]> {
    // Uncompressed 256x256 BGR BMP. Each participant's source has distinct pixels.
    let n = 256 * 256 * 3;
    let mut bytes = vec![0; 54 + n];
    bytes[..2].copy_from_slice(b"BM");
    bytes[2..6].copy_from_slice(&u32::try_from(54 + n).unwrap().to_le_bytes());
    bytes[10] = 54;
    bytes[14] = 40;
    bytes[18..22].copy_from_slice(&256_u32.to_le_bytes());
    bytes[22..26].copy_from_slice(&256_u32.to_le_bytes());
    bytes[26] = 1;
    bytes[28] = 24;
    for pixel in bytes[54..].as_chunks_mut::<3>().0 {
        pixel.copy_from_slice(&index.to_le_bytes()[..3]);
    }
    bytes.into()
}

#[test]
#[ignore = "200 resident profile avatar workload"]
#[expect(
    clippy::print_stderr,
    reason = "reports the manual benchmark measurements"
)]
fn single_source_change_cost() {
    let server = papo_sdk::ServerAddress::parse("https://lumen.example.invalid")
        .unwrap()
        .id();
    let account = AccountId::new(server, Uuid::from_u128(1001));
    let images = ImageCache::new(Arc::new(|| {}));
    let mut store = PictureCache::default();
    let bytes: Vec<_> = (0..200).map(avatar_bytes).collect();
    let subject = Uuid::from_u128(200);
    for (index, bytes) in bytes.iter().enumerate() {
        let user = Uuid::from_u128(index as u128 + 1);
        let image = images.load_scaled(
            bytes.clone(),
            super::super::avatar_reads::CARD_PHOTO_PT,
            1.0,
        );
        image.wait().unwrap();
        store.read_for_test(
            account,
            user,
            Pictures {
                avatar: Some(image),
                banner: None,
            },
        );
    }
    let resident_rgba_bytes: usize = (1..=200)
        .filter_map(|id| {
            let pic = store.get(account, Uuid::from_u128(id))?.avatar.as_ref()?;
            let [w, h] = pic.size()?;
            Some(w as usize * h as usize * 4)
        })
        .sum();
    let mut elapsed = Vec::new();
    let mut requests = 0;
    let mut decodes = 0;
    for sample in 0..21 {
        let replacement = avatar_bytes(sample + 1000);
        let start = Instant::now();
        for owner in store.changed(account, Some(&MediaSource::UserAvatar { user: subject })) {
            let AvatarOwner::User(user) = owner else {
                unreachable!()
            };
            let previous = store
                .get(account, user)
                .unwrap()
                .avatar
                .as_ref()
                .unwrap()
                .pixels()
                .signature();
            let src = if user == subject {
                replacement.clone()
            } else {
                bytes[usize::try_from(user.as_u128()).unwrap() - 1].clone()
            };
            let image = images.load_scaled(src, super::super::avatar_reads::CARD_PHOTO_PT, 1.0);
            image.wait().unwrap();
            requests += 1;
            decodes += usize::from(image.pixels().signature() != previous);
            store.read_for_test(
                account,
                user,
                Pictures {
                    avatar: Some(image),
                    banner: None,
                },
            );
        }
        elapsed.push(start.elapsed().as_micros());
    }
    assert_eq!(requests, 21);
    assert_eq!(decodes, 21);
    assert!(resident_rgba_bytes as u64 <= MAX_RGBA_BYTES);
    elapsed.sort_unstable();
    eprintln!(
        "profile_count=200 resident_rgba_bytes={resident_rgba_bytes} requests/update={} new_decoded_images/update={} p50_us={} p95_us={}",
        requests / 21,
        decodes / 21,
        elapsed[10],
        elapsed[19]
    );
}
