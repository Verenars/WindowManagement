# Performans ölçümleri

**22 Aralık 2026** · Mac Studio · Apple M5 Ultra · arm64 · macOS 27.3 (26C62) · iki adet 2560×1440, 165 Hz ekran · Window Studio 1.0.0

[Başlangıç](../README.md) · [Kullanım kılavuzu](kullanim.md) · [Geliştirme](gelistirme.md) · [Ölçüm aracı](../crates/tools/bench.rs) · [Canlı test](../crates/tools/live/main.rs)

## Sonuç

| Ne | Ölçülen |
| --- | ---: |
| Tuşa basmaktan pencerenin yeni yerinde görünmesine | ortanca 5 ms, en uzun 15 ms |
| Boştayken işlemci | %0,01 |
| Boştayken bellek | 17 MB |
| Pencere sürüklenirken işlemci, 125 Hz fare | %0,7 |
| Pencere sürüklenirken işlemci, 1000 Hz fare | %3,3 |
| Açılıştan ilk komuta | 108 ms |
| Paketin boyutu | 2,2 MB |

Ortanca yerleşim, bu ekranların tek bir karesinden (6,1 ms) kısa sürer.

## Tuştan yerleşime

Canlı test gerçek bir tuş olayı gönderir ve pencere sunucusu pencereyi yeni yerinde gösterene kadar geçen süreyi ölçer. Taşınan pencere boş bir AppKit penceresidir; içeriği ağır uygulamalar yeni boyutlarını daha geç çizer. Altı turda 240 tuşa basıldı. Turların ortancaları 4,6 ile 6,0 ms arasında, en uzun tek yerleşim 15,0 ms oldu.

Bu süre üç bölümden oluşur. Ortancalar, zaman damgaları eklenmiş bir derlemeyle 120 tuşta ölçüldü:

| Bölüm | Süre |
| --- | ---: |
| macOS tuşu Window Studio’ya iletir | 0,8 ms |
| Window Studio ekranları ve öndeki pencereyi okur, yeni çerçeveyi yazar ve sonucu doğrular | 1,2 ms |
| Taşınan uygulama ve pencere sunucusu pencereyi yeni yerinde gösterir | 3,1 ms |

Adımların tek tek süresi, ölçüm aracıyla:

| Adım | Ortanca | %95 |
| --- | ---: | ---: |
| Kısayolun yeni çerçevesini hesaplama | 0,03 µs | 0,03 µs |
| Sürüklerken bir fare hareketini işleme | 0,01 µs | 0,01 µs |
| 12 pencereyi ızgaraya eşleme | 0,9 µs | 1,0 µs |
| Ayar dosyasını çözümleme | 2,8 µs | 3,0 µs |
| Öndeki uygulamayı öğrenme | 0,06 µs | 0,06 µs |
| Ekranları okuma | 169 µs | 227 µs |
| Tek pencerenin yerini okuma | 72 µs | 86 µs |
| Bütün pencerelerin yerini okuma | 99 µs | 142 µs |
| Öndeki pencereyi uygulamasına sorma | 48 µs | 86 µs |
| Bütün pencereleri uygulamalarına sorma | 301 µs | 535 µs |

Bütün pencereleri yalnızca birden çok pencereyi ilgilendiren komutlar ve otomatik döşeme okur.

## Boşta ve sürüklerken

İşlemci süresi, uyanma sayısı ve bellek çekirdeğin süreç kayıtlarından (`proc_pid_rusage`) okundu. Yakalama açıktı, ayarlar varsayılandı.

| Durum | Süre | İşlemci | Uyanma | Bellek |
| --- | ---: | ---: | ---: | ---: |
| Boşta | 20 sn | 2,3 ms (%0,012) | 5 | 16,7 MB |
| Pencere sürüklenirken, 125 Hz fare | 5 sn | 37 ms (%0,7) | 2 | 16,9 MB |
| Pencere sürüklenirken, 1000 Hz fare | 5 sn | 165 ms (%3,3) | 1 | 16,9 MB |

Uygulama boştayken hiçbir şeyi yoklamaz; iş parçacıkları olay bekler. Boştaki ölçüm üç kez yapıldı, 0,7 ile 2,3 ms arasında kaldı; tabloda en yükseği duruyor. Fare yalnızca düğme basılıyken dinlenir. Başka bir uygulamaya geçmek ya da tıklamak kısa bir iş çıkarır; böyle bir 20 saniyede işlemci süresi 5 ms oldu.

## Fare olaylarının gecikmesi

macOS bir fare olayını, dinleyen uygulama geri verene kadar bekletir. Window Studio olayı önce geri verir, işini sonra yapar. Düğme basılı değilken fareyi hiç dinlemez, yani imlecin olağan hareketi etkilenmez.

Gönderilen bir sürükleme olayının alıcı pencereye ulaşma süresi, 1000 Hz fareyle, iki turun ortalaması:

| Durum | | Window Studio kapalı | Window Studio açık |
| --- | --- | ---: | ---: |
| Mac boşta | ortanca | 5,59 ms | 5,75 ms |
| | %95 | 6,27 ms | 6,41 ms |
| Bütün çekirdekler meşgul | ortanca | 5,34 ms | 5,43 ms |
| | %95 | 6,14 ms | 6,25 ms |

macOS sürükleme olaylarını ekran karelerinde (6,1 ms) toplar; sürenin neredeyse tamamı budur. Dinleyicinin iş parçacığı arayüz önceliğiyle çalışır. Bu öncelik olmadan, bütün çekirdekler meşgulken en uzun gecikme 36 ms’ye çıkıyordu; öncelikle 6–8 ms’de, uygulama kapalıykenki düzeyde kaldı.

## Açılış

Program başlatıldıktan ilk komutu yanıtlayana kadar geçen süre, sekizer denemelik üç turda ortanca 102, 108 ve 110 ms oldu; en uzunu 122 ms. Aynı turlarda hiçbir iş yapmayan en küçük AppKit menü çubuğu uygulaması 70, 75 ve 82 ms’de açıldı. Yani sürenin yaklaşık yüzde 70’i AppKit’indir.

Ayarlar penceresinin menü çubuğu ilk pencereyle birlikte kurulur. Baştan kurulduğunda AppKit yazma araçlarını da yüklüyor, açılış aynı koşullarda ortalama 25 ms uzuyor ve boştaki bellek 1,3 MB artıyordu.

## Bellek

| Durum | Bellek |
| --- | ---: |
| Menü çubuğunda beklerken | 17 MB |
| Kısayolla yerleştirdikten sonra | 17 MB |
| Izgara açıldıktan ya da bir ekran döşendikten sonra | 28 MB |
| Ayarlar ilk açıldığında | 34 MB |
| Bütün ayar sayfaları gezilirken, en çok | 96 MB |
| Ayarlar kapatıldıktan sonra | 59 MB |

Ayarlar penceresi pahalıdır: AppKit denetimleri, simgeleri ve yazı tiplerini ilk kullanımda yükler ve süreç kapanana kadar elinde tutar. Pencerenin kendisi kapanınca bırakılır. Belleği yeniden başlangıç değerine indirmek için uygulamayı yeniden açın.

## Sınırlar

- Ölçümler tek bir bilgisayarda ve gündelik kullanım sırasında yapıldı. Aynı anda açık olan uygulamalar sonuçları etkiler; ortanca değerlere bakın.
- Tuş gecikmesine klavyenin ve ekranın kendi gecikmesi dahil değildir.
- Hızlı bir işlemcide ölçüldü. Daha yavaş bir Mac’te süreler uzar.

## Yineleme

```sh
cargo bench -p window-tools
cargo run --release -p window-tools --bin ws-live -- keys
```
