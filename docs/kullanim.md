# Window Studio kullanım kılavuzu

[Başlangıç](../README.md) · [Geliştirme](gelistirme.md) · [Performans](performans.md)

[Kısayollar](#kısayollar) · [Sürükleme](#sürükleyerek-yakalama) · [Bölgeler](#bölgelerim) · [Izgara](#izgaradan-seçme) · [Tüm pencereler](#tüm-pencereler) · [Otomatik döşeme](#otomatik-döşeme) · [Düzenler](#düzenlerim) · [Uygulamalar](#uygulamalar) · [Komut satırı](#komut-satırı-ve-bağlantılar) · [Ayar dosyası](#ayar-dosyası) · [Sorun giderme](#sorun-giderme)

## İlk kullanım

1. Uygulamayı açın. Karşılama penceresi, eksik olan izni ve ayarı gösterir.
2. **İzin ver…** düğmesine basıp Sistem Ayarları’nda Window Studio’yu etkinleştirin. macOS pencereleri başka bir uygulamanın taşımasına yalnızca bu izinle olanak verir. İzin geldiği an uygulama çalışmaya başlar, yeniden açmanız gerekmez. Başka bir izin gerekmez.
3. **macOS’in kenar döşemesi** açıksa **Kapat** ile kapatın. Açık kalırsa sürüklerken iki önizleme birden çıkar.
4. **⌃⌥←** ile öndeki pencereyi ekranın sol yarısına yerleştirin.

macOS 27.3’te izin **Gizlilik ve Güvenlik → Sistem ve Uygulama Korumasını Geçersiz Kılma** altındadır ve uygulama uygulama verilebilir. **Tüm Uygulamalar**’ı seçmezseniz yalnızca seçtiğiniz uygulamaların pencereleri taşınır. Daha eski sürümlerde izin **Erişilebilirlik** altındadır.

## Kısayollar

Varsayılan kısayollar Magnet ile aynıdır. **⌃** Control, **⌥** Option, **⇧** Shift, **⌘** Command tuşudur.

| Kısayol | Yerleşim |
| --- | --- |
| ⌃⌥← · ⌃⌥→ · ⌃⌥↑ · ⌃⌥↓ | Sol, sağ, üst, alt yarı |
| ⌃⌥U · ⌃⌥I · ⌃⌥J · ⌃⌥K | Sol üst, sağ üst, sol alt, sağ alt çeyrek |
| ⌃⌥D · ⌃⌥F · ⌃⌥G | İlk, orta, son üçte bir |
| ⌃⌥E · ⌃⌥R · ⌃⌥T | İlk, orta, son üçte iki |
| ⌃⌥↩︎ | Ekranı kapla |
| ⌃⌥⇧↑ | Yüksekliği kapla, genişliği koru |
| ⌃⌥C | Boyutu değiştirmeden ortala |
| ⌃⌥⌫ | İlk yerleştirmeden önceki yere ve boyuta dön |
| ⌃⌥⌘→ · ⌃⌥⌘← | Sonraki, önceki ekran |
| ⌃⌥+ · ⌃⌥− | Büyüt, küçült; basılı tutunca sürer (klavyenizde bu işaretlerin basılı olduğu tuşlar) |
| ⌃⌥1 … ⌃⌥9 | Kendi çizdiğiniz bölgeler |
| ⌃⌥A | Izgaradan seç |
| ⌃⌥Z · ⌃⌥⇧Z | Yerleşimi geri al, yinele |

Türkçe Q klavyede artı ayrı bir tuşta durmaz; büyütme, eksi işaretinin yanındaki tuştadır. Geçerli tuşları **Ayarlar → Kısayollar** ve `window-studio actions` gösterir.

Bunların dışında dörtte, altıda, sekizde ve dokuzda birler, yatay üçte birler, yalnızca genişliği ya da yüksekliği değiştirme, kenara taşıma, tüm pencereleri dizme ve pencereler arasında geçiş gibi eylemler vardır. Toplam 116 eylemin her birine kısayol verebilirsiniz.

**Kısayol değiştirmek için** Ayarlar → Kısayollar’da alana tıklayıp yeni tuşlara basın. **⌫** kısayolu siler, **esc** vazgeçer. Kısayol başka bir eylemdeyse ondan alınır. Başka bir uygulama aynı kısayolu kullanıyorsa satırda uyarı çıkar.

### Aynı kısayola tekrar basmak

- **Yarımlar:** ⌃⌥← yeniden basılınca pencere soldaki ekranın sağ yarısına geçer. Solda ekran yoksa genişliği üçte iki, üçte bir ve yarım arasında değişir.
- **Çeyrekler:** genişlik aynı sırayla değişir, yükseklik yarım kalır.
- **Üçte birler ve küçük parçalar:** pencere yandaki parçaya geçer. Ortadaki parçalar yerinde kalıp genişler ve daralır.

**Ayarlar → Yerleşim → Kısayola tekrar basınca** bölümünde yalnızca boyut değiştirmeyi, yalnızca ekran değiştirmeyi ya da hiçbir şey yapmamayı seçebilirsiniz. Orada sıradaki boyutları da belirler, ekranı kaplama kısayolunun ikinci basışta eski boyuta dönmesini sağlarsınız.

### Dikey ekranlar

Üçte bir, dörtte bir, altıda bir ve sekizde bir yerleşimleri dikey ekranda kendiliğinden döner: “ilk üçte bir” sol yerine üst üçte biri verir. Yarımlar, çeyrekler ve dokuzda birler dönmez.

### Boyutu sınırlı pencereler

Bazı pencereler istenen boyuta küçülmez ya da büyümez. Böyle bir pencere, istenen alanın ilgili kenarına yaslanır: sağ yarıya gönderilen dar bir pencere ekranın sağ kenarında durur, orta üçte bire gönderilen ortalanır. Pencereler birlikte dizilirken yerine sığmayan pencere komşusunun üzerine gelebilir ama ekranın dışına taşmaz.

## Sürükleyerek yakalama

Pencereyi başlığından tutup ekranın kenarına ya da köşesine götürün. Pencerenin alacağı yer önizlenir; bırakınca oraya yerleşir.

| Yatay ekranda | Sonuç |
| --- | --- |
| Üst kenar | Ekranı kapla |
| Sol ve sağ kenar | Yarım. Kenarın uçlarına yakınken üst ya da alt yarı |
| Köşeler | Çeyrek |
| Alt kenar | Üçte birler. Yana kaydırınca iki üçte bir birleşir |

Dikey ekranda yan kenarlar üçte birleri, alt kenar yarımları verir. Her kenar ve köşe için sonucu **Ayarlar → Yakalama**’da iki yön için ayrı ayrı seçebilirsiniz: yarım, üçte bir, dörtte bir, altıda bir, sekizde bir, herhangi bir sabit yerleşim ya da kapalı.

- **esc** sürüklemeyi yakalamadan bitirir.
- Yerleştirilmiş bir pencereyi kenardan uzaklaştırınca pencere eski boyutuna döner.
- İki ekranın birleştiği kenarda önizleme kısa bir beklemeden sonra çıkar. Böylece yalnızca karşıya geçerken yanıp sönmez.
- Yanlışlıkla yakalamayı önlemek için bir tuş belirleyebilirsiniz. Yakalama o zaman yalnızca bu tuş basılıyken çalışır.
- İzleme dörtgeninde hedef değiştikçe hafif bir dokunuş hissedersiniz.

### Boş alanı doldurma

Bir pencereyi sürükleyerek yerleştirdiğinizde öteki pencereler kalan boş alanda küçük kartlar olarak önerilir. Karta tıklayın ya da ok tuşlarıyla seçip **↩︎** ile onaylayın. **esc** kapatır. Öneriyi kısayollarda da açabilir ya da tümüyle kapatabilirsiniz.

### Komşu pencereler

Yan yana yerleştirilmiş iki pencereden birinin kenarını çekince öbürü de uyar ve aralarında boşluk kalmaz. Dörtlü bir düzende ortadaki çizgiyi çekmek, o çizgiye dayanan bütün pencereleri birlikte değiştirir. Komşu pencere o kadar küçülemiyorsa bıraktığınızda çizgi, ikisinin de sığdığı yere döner.

### Herhangi bir yerinden tutma

**Ayarlar → Genel → Herhangi bir yerinden tut** bölümünde iki tuş birleşimi seçebilirsiniz. Birincisi basılıyken pencereyi her yerinden sürükleyebilir, ikincisi basılıyken en yakın köşesinden boyutlandırabilirsiniz. **esc** pencereyi eski yerine döndürür. Varsayılan olarak ikisi de kapalıdır.

## Bölgelerim

Geniş ekranlarda hazır yerleşimler yetmezse kendi bölgelerinizi çizin. **Ayarlar → Bölgeler**’de boş alanda sürükleyerek bölge çizin, içinden tutup taşıyın, kenarından boyutlandırın, **⌫** ile silin. **⌥** basılıyken bölgeler üst üste de çizilebilir. En çok dokuz bölge olur; ilk kurulumda geniş ekranlara uygun üç sütun hazır gelir.

- **⌃⌥1 … ⌃⌥9** öndeki pencereyi bölgeye yerleştirir.
- Pencereyi sürüklerken **⇧** tuşunu basılı tutunca bölgeler görünür. İki bölgenin arasına gelirseniz ikisi birleşir.
- Dikey ekranda bölgeler ekranla birlikte döner.

Bölgeler fare olmadan da düzenlenir. **Bölge ekle** ortaya yeni bir bölge koyar; düzenleyici klavyeyi alınca **1–9** bölge seçer, oklar taşır, **⇧** ile oklar boyutlandırır, **⌫** siler, **esc** seçimi bırakır.

## Izgaradan seçme

**⌃⌥A** öndeki pencere için bir ızgara açar. Fareyle hücreleri seçip bırakın ya da klavyeyi kullanın.

| Tuş | İşlev |
| --- | --- |
| ← ↑ → ↓ | Seçimi taşır |
| ⇧ ile oklar | Seçimi genişletir |
| ⇥ | Sonraki ekrana geçer |
| ↩︎ | Pencereyi yerleştirir |
| esc | Kapatır |

Izgara varsayılan olarak 12 sütun ve 8 satırdır; ikisini de 2 ile 24 arasında değiştirebilirsiniz.

## Tüm pencereler

Menüdeki **Tüm pencereler** bölümü ekrandaki bütün pencereleri birlikte dizer. Her pencere, gittiği yere en kısa yoldan ulaşacak biçimde eşleştirilir.

- **Izgara, sütun, satır**: ekranı eşit böler.
- **Ana pencere ve yığın**: öndeki pencere büyük alana, ötekiler yanına alt alta gelir.
- **Sarmal**: her pencere kalan alanın yarısını alır.
- **Basamakla**: pencereler başlıkları görünecek biçimde üst üste durur.
- **Bu uygulamayı döşe** ve **basamakla**: yalnızca öndeki uygulamanın pencerelerini dizer.
- **Sağ ve solu değiştir**: bütün düzeni ayna gibi çevirir.
- **Tümünü bu ekrana topla**: öteki ekranlardaki pencereleri getirir.

**⌃⌥Z** bu toplu değişikliklerin tümünü tek seferde geri alır.

**Odak ve yer değiştirme** eylemleri, verdiğiniz yöndeki en yakın pencereye geçer ya da onunla yer değiştirir. Üst üste duran pencereler arasında **Üst üste duranlar arasında geç** ile dolaşabilirsiniz. Bu eylemlerin varsayılan kısayolu yoktur.

## Otomatik döşeme

Menüden **Bu ekranı otomatik döşe**’yi seçin. Ekrandaki pencereler hemen döşenir; açılan her pencere yerini alır, kapananın yeri ötekilere kalır. Her ekran ayrı ayrı açılıp kapatılır.

- Bir pencereyi başka bir pencerenin üzerine sürükleyip bırakınca ikisi yer değiştirir.
- Pencerenin kenarını çekmek ya da **⌃⌥+**, **⌃⌥−** kullanmak ana pencerenin payını değiştirir.
- **Tüm pencereler** menüsünden başka bir dizilim seçerseniz ekran o dizilimle sürer. **Sağ ve solu değiştir** ana pencereyi öteki yana alır.
- Başka bir ekrandan sürüklediğiniz ya da **⌃⌥⌘→** ile gönderdiğiniz pencere döşemeye katılır.
- Bir pencereye belirli bir yer verirseniz (yerleşim kısayolu, bölge, ızgara ya da kayıtlı düzen) döşemeden ayrılır ve önde durur. O andan sonra her ekrandaki gibi sürüklenir ve kenarlara yakalanır. **⌃⌥⌫** onu yeniden döşemeye katar.
- **⌃⌥Z** burada da son adımı geri alır: yer değiştirmeyi, dizilimi, payı, döşemeye katılmayı ve ondan ayrılmayı.
- Boyutu değişmeyen pencereler, iletişim kutuları ve yok saydığınız uygulamalar döşemeye girmez.

Başlangıç dizilimini ve ana pencerenin payını **Ayarlar → Yerleşim → Izgara ve döşeme**’de seçin.

## Düzenlerim

Bir düzen, açık pencerelerin hangi ekranda ve nerede durduğunu hatırlar. **Ayarlar → Düzenler**’de ya da menüde **Şu anki düzeni kaydet** ile kaydedin; menüden, kısayolla (ilk beş düzen), komut satırından ya da bağlantıyla uygulayın.

Düzende yalnızca uygulama kimlikleri ve konumlar saklanır; pencere başlıkları kaydedilmez. Düzen uygulamaları açmaz, açık olan pencereleri yerleştirir. Konumlar ekranın oranı olarak tutulduğu için düzen farklı çözünürlükte de çalışır.

## Ekranlar değişince

Bir ekranı çıkarıp yeniden taktığınızda ya da Mac uykudan döndüğünde pencereler o ekran düzenindeki eski yerlerine döner. Konumlar yalnızca bellekte tutulur ve uygulama kapanınca silinir. İstemezseniz **Ayarlar → Genel → Ekran bağlanınca pencereleri geri koy** seçeneğini kapatın.

## Uygulamalar

**Yok saymak** için uygulama öndeyken menüden **“…” uygulamasını yok say**’ı seçin. O uygulamanın pencereleri taşınmaz ve uygulama öndeyken kısayollar ona kalır. Kendi araç panelleri taşınınca bozulan birkaç uygulama ilk kurulumda listededir.

**Açılış yeri** vermek için Ayarlar → Uygulamalar’da uygulamayı ekleyip bir yerleşim, isterseniz bir ekran seçin. Uygulamanın yeni pencereleri doğrudan oraya açılır.

## Komut satırı ve bağlantılar

Paketin içindeki program, çalışan uygulamaya komut iletir. Kolay erişim için kısa bir ad verin:

```sh
alias window-studio='"/Applications/Window Studio.app/Contents/MacOS/window-studio"'
```

| Komut | İşlev |
| --- | --- |
| `window-studio left-half` | Öndeki pencereye bir eylem uygular |
| `window-studio region 3x2:0,0,2,1` | Ekranı 3 sütun ve 2 satıra böler; sol üstten başlayarak 2 sütun ve 1 satırı doldurur |
| `window-studio on com.apple.Safari right-half` | Komutu öndeki değil, bu uygulamanın penceresine uygular |
| `window-studio layout "Çalışma"` | Kayıtlı bir düzeni uygular |
| `window-studio status` | Ekranları ve öndeki pencereyi yazar |
| `window-studio actions` | Bütün eylemleri kısayollarıyla listeler |
| `window-studio settings` · `reload` · `quit` | Ayarları açar, ayar dosyasını yeniden okur, uygulamadan çıkar |

Çıkış kodu 0 başarı, 1 yapılamayan işlem, 2 yanlış kullanım, 3 uygulamanın çalışmadığı anlamına gelir. Komutlar yalnızca sizin kullanıcı hesabınızın erişebildiği yerel bir sokettan geçer.

Eylemler bağlantı olarak da çalışır. Kestirmeler, Raycast ya da bir betikten kullanabilirsiniz:

```sh
open "windowstudio://left-half"
open "windowstudio://layout/Çalışma"
open "windowstudio://on/com.apple.Safari/right-half"
```

Bağlantıları herhangi bir web sayfası da açabileceği için `status`, `reload` ve `quit` bağlantıyla çalışmaz.

## Ayar dosyası

Bütün ayarlar tek bir metin dosyasındadır:

```
~/Library/Application Support/Window Studio/settings.conf
```

**Ayarlar → Genel → Ayar dosyası** bölümünden gösterebilir, dışa ve içe aktarabilirsiniz. Dosyayı elle düzenlerseniz değişiklikler başka bir uygulamaya geçtiğinizde ya da `window-studio reload` ile okunur. Anlaşılmayan satırlar atlanır ve satır numarası ekranda gösterilir. Uygulama, elle düzenlediğiniz bir dosyanın üzerine ilk kez yazarken öncekini `settings.previous.conf` adıyla saklar.

```ini
[gaps]
inner = 8
top = 8

[shortcuts]
center-half = ctrl+alt+h
first-third = none

[zones]
zone = 12x1:0,0,3,1

[rules]
rule = com.apple.Safari right-half
```

Kısayollarda `ctrl`, `alt`, `shift` ve `cmd` adları kullanılır. `none` kısayolu kaldırır. Dosyada yalnızca varsayılandan farklı kısayollar bulunur.

## Gizlilik

Window Studio ağ bağlantısı kurmaz, ekranı kaydetmez ve bastığınız tuşları okumaz; Ekran Kaydı ve Giriş İzleme izni istemez. Kısayollar macOS’e ayrı ayrı kaydedilir. Fare hareketleri yalnızca düğme basılıyken izlenir. Pencere başlıkları yalnızca boş alan önerisinde gösterilir ve saklanmaz. Sorun günlüğünde uygulama kimlikleri bulunabilir; günlük de ayarlar gibi yalnızca bu Mac’te durur.

## Sorun giderme

**Hiçbir pencere taşınmıyor.** Menünün en üstünde **Erişilebilirlik izni ver…** satırı varsa izin eksiktir. Uygulamayı yeniden derlediyseniz ya da taşıdıysanız macOS eski izni geçersiz sayabilir: listeden Window Studio’yu kaldırıp yeniden ekleyin.

**Bir kısayol çalışmıyor.** Ayarlar → Kısayollar’da uyarı işareti varsa başka bir uygulama aynı kısayolu almıştır. Magnet ya da Rectangle açıksa kapatın. Uygulama yok sayılanlar listesindeyse kısayollar o uygulamaya kalır.

**Sürüklerken iki önizleme çıkıyor.** macOS’in kendi döşemesi açıktır. Ayarlar → Yakalama’da **Kapat** düğmesine basın.

**Üst kenara sürükleyince Mission Control açılıyor.** Sistem Ayarları → Masaüstü ve Dock → Mission Control bölümündeki ilgili seçeneği kapatın.

**Menü çubuğundaki simge kayboldu.** Uygulamayı Finder’dan yeniden açın; ayarlar penceresi açılır.

**Tam ekran pencereler.** macOS’in tam ekran modundaki pencereler ayrı bir alandadır ve taşınamaz. Önce tam ekrandan çıkın.

**Hata bildirmek.** Arka planda bir şey ters giderse nedeni `~/Library/Logs/Window Studio.log` dosyasına yazılır. Dosyayı **Ayarlar → Hakkında → Sorun günlüğü** gösterir; sorun yoksa dosya da yoktur. Bildirime ilgili satırları ve `window-studio status` çıktısını ekleyin.
