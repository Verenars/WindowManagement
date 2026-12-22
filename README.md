# Window Studio

**macOS için pencere yöneticisi** · Apple Silicon · macOS 26+ · Rust 2024 · [MIT](LICENSE) · [English](README.en.md)

Pencereleri kısayolla, ekranın kenarına sürükleyerek ya da menü çubuğundan yerleştirin. **⌃⌥←** öndeki pencereyi sol yarıya, **⌃⌥↩︎** bütün ekrana koyar. Varsayılan kısayollar Magnet ile aynıdır.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/menu-koyu.png">
    <img src="docs/menu.png" width="29%" align="middle" alt="Window Studio menüsü: yarımlar, köşeler, üçte birler, ekranlar arası geçiş ve kısayolları">
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/bolgeler-koyu.png">
    <img src="docs/bolgeler.png" width="69%" align="middle" alt="Bölge düzenleyici: ekran üç bölgeye ayrılmış, altında hazır bölgeler ve bölgelerin kısayolları">
  </picture>
</p>

[Kullanım kılavuzu](docs/kullanim.md) · [Geliştirme](docs/gelistirme.md) · [Performans ölçümleri](docs/performans.md) · [Sürüm notları](CHANGELOG.md)

## Neler yapabilirsiniz?

- **Kısayolla yerleştirin.** Yarım, çeyrek, üçte bir, dörtte bir ve daha küçük parçalar. Aynı kısayola tekrar basınca pencere yandaki ekrana geçer ya da boyutu değişir. **⌃⌥Z** geri alır.
- **Sürükleyerek yakalayın.** Pencereyi kenara ya da köşeye götürün, yerini önizleyin, bırakın. Kalan boş alan için öteki pencereler önerilir. Uzaklaştırınca pencere eski boyutuna döner.
- **Kendi bölgelerinizi çizin.** Geniş ekranı istediğiniz gibi bölün, sürüklerken **⇧** ile kullanın. **⌃⌥A** ile ızgaradan herhangi bir alanı seçin.
- **Tüm pencereleri birlikte dizin.** Izgara, sütun, ana pencere ve yığın, sarmal ya da basamak. İsterseniz ekran kendiliğinden döşeli kalsın.
- **Düzenlerinizi saklayın.** Hangi pencerenin hangi ekranda durduğunu kaydedip tek kısayolla geri getirin. Ekran çıkarılıp takılınca pencereler yerine döner.
- **Betikten yönetin.** Bütün eylemler komut satırından ve `windowstudio://` bağlantılarıyla da çalışır.

Görseller: [ızgara](docs/izgara.png) · [yakalama ayarları](docs/yakalama.png) · [kısayollar](docs/kisayollar.png)

## Kendi Mac’inizde deneyin

Apple Silicon, macOS 26 veya üstü, güncel Xcode ve [Rustup](https://rustup.rs/) gerekir.

```sh
git clone https://github.com/Verenars/WindowManagement.git
cd WindowManagement
rustup update stable
cargo pack-studio
open "dist/adhoc/Window Studio.app"
```

Sürekli kullanacaksanız uygulamayı **Uygulamalar** klasörüne taşıyıp oradan açın. Paket yerel kullanım için derlenir; depoda hazır uygulama, dağıtım sertifikası veya noter onaylı indirme bulunmaz. [Paketleme seçenekleri ve testler](docs/gelistirme.md)

## İlk kullanım

1. Karşılama penceresindeki **İzin ver…** ile Erişilebilirlik iznini verin. macOS pencereleri taşımaya yalnızca bu izinle olanak verir.
2. macOS’in kendi kenar döşemesi açıksa aynı pencereden kapatın. İkisi birden açıkken sürüklerken iki önizleme çıkar.
3. Bir pencere seçin ve **⌃⌥←** tuşlarına basın. Magnet ya da Rectangle açıksa önce onu kapatın, aynı kısayolları kullanırlar.

## Gizlilik

Window Studio ağ bağlantısı kurmaz, ekranı kaydetmez ve bastığınız tuşları okumaz. Ayarlar tek bir metin dosyasında durur; pencere başlıkları kaydedilmez. Yalnızca açık macOS arayüzleri kullanılır. [Ayrıntılar](docs/kullanim.md#gizlilik) · [Güvenlik bildirimi](SECURITY.md)

## Katkı ve lisans

Uygulama tümüyle Rust ile yazılmıştır ve beş paketi [crates](crates) altında yer alır. Konum hesaplarının tamamı, macOS’ten bağımsız sınanan [çekirdektedir](crates/core/lib.rs). [Katkı kılavuzu](CONTRIBUTING.md) · [MIT lisansı](LICENSE) · [Üçüncü taraf bildirimleri](THIRD_PARTY.md)
