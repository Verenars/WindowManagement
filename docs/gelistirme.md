# Geliştirme kılavuzu

[Başlangıç](../README.md) · [Katkı](../CONTRIBUTING.md) · [Ölçümler](performans.md)

## Katmanlar

Kök [Cargo.toml](../Cargo.toml) beş paketlik bir Cargo çalışma alanını tanımlar. Bağımlılıklar tek yönlüdür ve [mimari testi](../crates/tools/tests/architecture.rs) bunu denetler.

| Paket | İşi | Bağımlı olduğu katman |
| --- | --- | --- |
| [window-core](../crates/core/lib.rs) | Eylemler, konum ve boyut hesapları, geçmiş, bölgeler, düzenler, ayar dosyası | Hiçbiri. `unsafe` yasak, dış bağımlılık yok |
| [window-macos](../crates/macos/lib.rs) | Erişilebilirlik, ekranlar, kısayollar, fare olayları, izinler | core |
| [window-ui](../crates/ui/lib.rs) | Menü, ayarlar, önizleme, ızgara, karşılama | core, macos |
| [window-studio](../crates/app/main.rs) | Uygulama, komut satırı, iş parçacıkları | core, macos, ui |
| [window-tools](../crates/tools/Cargo.toml) | Paketleme, simge, canlı test, ölçüm | core, macos |

Bir eylemin adı, kısayolu, grubu ve ne yaptığı yalnızca [eylem tablosunda](../crates/core/action.rs) yazar. Menü, ayarlar, komut satırı ve ayar dosyası bu tabloyu okur. Yeni bir eylem çoğu zaman tek satırdır.

Bütün koordinatlar macOS’in genel düzenindedir: başlangıç sol üst, y aşağı doğru, birim nokta. AppKit’in ters y ekseni yalnızca `window-ui` içinde çevrilir.

## İş parçacıkları

| İş parçacığı | Ne zaman çalışır | Görevi |
| --- | --- | --- |
| Ana | Hep | Arayüz, genel kısayollar, ayarlar |
| engine | Hep, iş yokken uyur | Pencereleri taşıyan tek yer. İşler sırayla yapılır |
| pointer | Yakalama açıkken | Sürüklemenin ne anlama geldiğine karar verir |
| observer | Otomatik döşeme ya da açılış yeri varken | Açılan ve kapanan pencereler |
| control | Hep, istek yokken uyur | Komut satırının soketi |

Yavaş bir uygulama yalnızca motoru bekletir; menü, önizleme ve fare etkilenmez. Hiçbir iş parçacığı boştayken zamanlayıcıyla yoklama yapmaz.

Bir kısayolun yolu: Carbon kısayolu ana iş parçacığına gelir, denetleyici motora bir iş bırakır, motor öndeki pencerenin çerçevesini okur, çekirdek yeni çerçeveyi hesaplar, motor çerçeveyi yazar ve pencerenin gerçekten nereye geldiğini okuyarak gerekirse düzeltir.

## Derleme ve paketleme

Apple Silicon bir Mac, macOS 26 veya üstü, macOS 26 SDK veya yenisini içeren Xcode ve en az Rust 1.100 gerekir. Kısa komutlar [.cargo/config.toml](../.cargo/config.toml) dosyasındadır.

| Komut | İşlev |
| --- | --- |
| `cargo studio` | Uygulamayı geliştirme kipinde açar |
| `cargo pack-studio` | `dist/adhoc/Window Studio.app` paketini üretir ve doğrular |
| `cargo pack-studio --development` | Kendi geliştirme sertifikanızla imzalar |
| `cargo pack-studio --development --install` | Ayrıca `/Applications` klasörüne kurar |
| `cargo icon-studio` | Simgeyi yeniden çizer |
| `cargo live-studio` | Uygulamayı derler ve canlı testi çalıştırır |
| `cargo live-studio --package` | İmzalı paketi üretir ve onu yalnızca kendi izniyle dener |
| `cargo bench -p window-tools` | Bir komutun adımlarını tek tek ölçer |

macOS erişilebilirlik iznini uygulamanın imzasına bağlar. Sertifikasız paketin imzası her derlemede değişir, bu yüzden izin yeniden istenir. Düzenli kullanacaksanız `--development` seçin. Terminalden `cargo studio` ile açılan uygulama Terminal’in iznini kullanır.

## Testler

```sh
cargo fmt --all --check
cargo lint-studio
cargo test --workspace --all-targets --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

Birim testleri pencere açmaz ve izin istemez. Sürükleme, sahte bir ekranla olay olay sınanır.

**Canlı test** uygulamayı kendi ayar klasörüyle açar, kendi pencerelerini oluşturur ve her komuttan, tuştan ve sürüklemeden sonra pencerenin gerçekte nerede durduğuna bakar. Çalışan uygulamalarınız denenen kopyanın yok sayılanlar listesine alınır, pencereleri yerinden oynamaz. Tuşlar ve sürüklemeler yalnızca testin kendi pencerelerine gider; araya başka bir pencere girerse o senaryo durur. Bir dakika boyunca fareye ve klavyeye dokunmayın.

```sh
cargo live-studio
cargo live-studio edges zones
cargo live-studio --package
```

Terminal’in Erişilebilirlik izni gerekir. Çalışan bir Window Studio, Magnet ya da Rectangle varsa önce kapatın.

macOS, terminalden başlatılan uygulamayı Terminal’in parçası sayar ve ona Terminal’in bütün izinlerini verir. Uygulamanın kendisinde eksik olan bir izin bu yüzden orada görünmez. `--package` imzalı paketi macOS’e açtırır ve aynı denetimleri yalnızca paketin kendi izniyle yapar. Paketi önce bir kez açıp Erişilebilirlik iznini verin. Sürümden önce iki kipi de çalıştırın.

`WINDOW_STUDIO_HOME` değişkeni ayar klasörünü değiştirir. Denemelerde kendi ayarlarınıza dokunmamak için kullanın.

Arayüzü motor olmadan görmek için galeri örneği vardır. Komutları standart girdiden okur:

```sh
cargo build -p window-ui --example gallery
(echo menu; sleep 5) | target/debug/examples/gallery
```

## Bilinmesi gerekenler

- **Yalnızca açık arayüzler.** Pencere numarasını erişilebilirlik öğesine bağlayan özel çağrı kullanılmaz. Eşleştirme [çerçevelerle](../crates/macos/windows.rs) yapılır; açılma canlandırması ve sürükleme sırasında iki tarafın birkaç milisaniye farklı olduğu hesaba katılır.
- **Pencereler söz dinlemeyebilir.** Bazıları boyutunu geç değiştirir, bazıları ızgaraya yuvarlar, bazıları küçülmez. [Yerleştirme kodu](../crates/macos/placing.rs) sonucu okur, kısa aralıklarla yeniden dener ve kabul edilen boyutu doğru kenara yaslar.
- **Kendi pencerelerimiz.** macOS, bir uygulamanın kendi penceresi için gelen erişilebilirlik isteğini soran iş parçacığında yanıtlar ve bu yalnızca ana iş parçacığında olabilir. [ax.rs](../crates/macos/ax.rs) bu istekleri kendisi oraya taşır.
- **Taşıma mı, boyutlandırma mı?** Basıldıktan sonra boyutu değişen her pencere boyutlandırılmıyor: macOS döşenmiş pencereye eski boyutunu geri verir, yeni pencereyi de küçükten büyüterek açar. [drag.rs](../crates/app/drag.rs) bu yüzden yalnızca tutulan kenarın oynayıp oynamadığına bakar.
- **Fareyi etkin bir dinleyici izler.** macOS yalnızca bakan dinleyici için Erişilebilirlik’ten başka Giriş İzleme izni de ister; o izin yoksa hata vermez, dinleyiciyi kapalı bırakır. Olayı değiştirebilen türüne Erişilebilirlik yeter, ama sistem onun yanıtını bekler. [pointer.rs](../crates/macos/pointer.rs) bu yüzden olayı önce geri verir, işini sonra yapar; [lifecycle.rs](../crates/app/lifecycle.rs) de arka plandaki uygulamaları yavaşlatan App Nap’i bu uygulama için kapatır. [Ölçümler](performans.md#fare-olaylarının-gecikmesi)
- **Geri alma.** Her komut bir sıra numarası alır; değiştirdiği [pencereler](../crates/core/history.rs) ve [döşemeler](../crates/core/tiled.rs) aynı numarayı taşıdığı için birlikte geri alınır. Döşemenin kendi yaptığı taşımalar adım sayılmaz.
- **Carbon kısayolları.** Tuşları okumadan genel kısayol almanın tek açık yolu budur. `objc2` bu işlevleri içermediği için altı bildirim [hotkeys.rs](../crates/macos/hotkeys.rs) içindedir.
- **Menü çubuğu ilk pencereyle kurulur.** AppKit, ana menüyü alınca yazma araçlarını da yükler. [Arayüz](../crates/ui/lib.rs) onu bu yüzden ayarlar ya da karşılama penceresi açılana kadar bekletir; [ölçümler](performans.md#açılış) farkı gösterir.
- **Hatalar.** `Result` hiçbir yerde sessizce atılmaz. Kullanıcının bir şey yapabileceği sorun ekranda söylenir, arka plandakiler [günlük dosyasına](../crates/app/journal.rs) yazılır. macOS 27.3 `NSLog` iletilerini sistem günlüğünde gizlediği için uygulamanın kendi dosyası vardır.
- **macOS 27.3 izni uygulama uygulama verilebilir.** İzin durumu saklanmaz, her seferinde sorulur.
