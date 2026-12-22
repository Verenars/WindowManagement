# Katkı kılavuzu

Hata bildiriminde macOS sürümünü, işlemciyi, ekran düzenini, Window Studio sürümünü ve tekrarlama adımlarını yazın. Sorun tek bir uygulamada görülüyorsa adını, **Ayarlar → Hakkında → Sorun günlüğü** bir dosya gösteriyorsa ilgili satırları ekleyin. Türkçe veya İngilizce yazabilirsiniz. Güvenlik konularında [özel bildirim yolunu](SECURITY.md) kullanın.

## Değişiklik yaparken

- [Geliştirme kılavuzundaki](docs/gelistirme.md) katmanları koruyun. Konum ve boyut hesapları `window-core` paketinde kalır; bu paketin bağımlılığı ve `unsafe` kodu yoktur.
- Yeni davranışı test edin. Hata düzeltmesine, hata geri gelirse başarısız olacak bir test ekleyin.
- Üretim kodunda `unwrap()` ve `expect()` kullanmayın; testlerde serbesttir. Hataları yutmayın: kullanıcının bir şey yapabileceği sorun ekranda söylenir, gerisi [günlüğe](crates/app/journal.rs) yazılır. Zorunlu `unsafe` bloklarında koşulları `// SAFETY:` açıklamasında belirtin.
- Yalnızca açık macOS arayüzlerini kullanın. Özel sistem çağrıları kabul edilmez.
- Performans iddialarında aynı derleme profiliyle ölçülmüş önceki ve sonraki sonuçları verin.

## Yerel denetim

Kararlı Rust araç zinciri yeterlidir. Komutları depo kökünden çalıştırın.

```sh
cargo fmt --all --check
cargo lint-studio
cargo test --workspace --all-targets --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

Pencere taşıyan bir değişiklikte canlı testi de çalıştırın. Bir dakika kadar sürer, fareyi ve klavyeyi kullanır, ama yalnızca kendi açtığı pencereleri taşır.

```sh
cargo live-studio
```

## In English

Reports and pull requests in English are welcome. Please include your macOS version, display setup, steps to reproduce, and the lines from **Settings → About → Problem log** if there are any. Run the checks above before opening a pull request.
