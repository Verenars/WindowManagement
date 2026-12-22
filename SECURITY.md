# Güvenlik ve gizlilik

## Özel bildirim

Güvenlik sorununu herkese açık bir issue, yorum veya pull request içinde anlatmayın. Depoda etkinse **Security → Advisories → Report a vulnerability** yolunu kullanın. Seçenek yoksa ayrıntı vermeden özel bildirim kanalının açılmasını isteyin.

## Uygulamanın erişebildikleri

- **Erişilebilirlik izni.** Pencereleri taşımak için gereklidir. İzin, uygulamaya öteki uygulamaları denetleme olanağı verir; bu yüzden yalnızca güvendiğiniz bir derlemeye verin. Window Studio pencerelerin konumunu, boyutunu, türünü ve başlığını okur. Başlıklar yalnızca pencere seçicide gösterilir ve saklanmaz.
- **Fare olayları.** Sürüklemeyi izlemek için sol düğmenin basılma, sürükleme ve bırakma olayları okunur ve değiştirilmeden geri verilir. Tek istisna: taşıma ya da boyutlandırma tuşu seçtiyseniz bu tuşlarla yaptığınız sürükleme alttaki uygulamaya ulaşmaz.
- **Klavye.** Yazdıklarınız okunmaz, Giriş İzleme izni istenmez; kısayolları macOS bildirir.
- **Ağ.** Uygulama ağa bağlanmaz, ölçüm veya çökme bilgisi göndermez.
- **Disk.** `~/Library/Application Support/Window Studio` klasörüne yalnızca ayarlar yazılır. Klasör 0700, dosyalar 0600 izinlidir. Düzenlerde uygulama kimlikleri ve pencere konumları bulunur, başlıklar bulunmaz. Arka planda bir sorun çıkarsa nedeni ve ilgili uygulamanın kimliği `~/Library/Logs/Window Studio.log` dosyasına yazılır; bu dosya da 0600 izinlidir ve en çok 64 KB olur.

## Dışarıdan komutlar

- `window-studio` komutu, aynı klasördeki 0600 izinli bir Unix soketiyle konuşur. Bu sokete yalnızca sizin hesabınızdaki programlar bağlanabilir.
- `windowstudio://` bağlantılarını herhangi bir web sayfası açabilir. Bu yüzden bağlantılar yalnızca pencere yerleştirebilir ve ayarları gösterebilir. Durum okuma, ayarları yeniden yükleme ve çıkış bağlantıyla çalışmaz.

## Private reports in English

Use **Security → Advisories → Report a vulnerability** when available. If it is disabled, ask for a private channel without describing the issue. The application never connects to the network, reads no keystrokes, and stores nothing but its settings and a small log of problems.
