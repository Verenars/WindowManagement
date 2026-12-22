# Üçüncü taraf bildirimleri · Third-party notices

## Rectangle

Window Studio kendi Rust kodunu kullanır. Aşağıdaki davranışlar [Rectangle](https://github.com/rxhanson/Rectangle) kaynak kodundan uyarlanmıştır ya da ona dayanır. Rectangle MIT lisanslıdır.

Window Studio is written in Rust. The behaviour below was adapted from, or is based on, the source code of [Rectangle](https://github.com/rxhanson/Rectangle), which is available under the MIT License.

- Pencereyi ekranlar arasında oranını koruyarak taşıma · Moving a window between displays in proportion ([display.rs](crates/core/display.rs))
- Yinelenen kısayolun boyutu veya ekranı değiştirmesi, kenarda duran pencerenin boyutlandırılması · Repeated shortcuts, and resizing a window that touches an edge ([placement.rs](crates/core/placement.rs))
- Sürükleme alanlarının varsayılan yerleşimi · Default layout of the snap areas ([snap.rs](crates/core/snap.rs))
- Boyut ve konumun yazılma sırası · Order in which size and position are written ([placing.rs](crates/macos/placing.rs))
- Varsayılan olarak yok sayılan uygulamalar · Applications ignored by default ([settings.rs](crates/core/settings.rs))

```text
MIT License

Copyright (c) 2019-2026 Ryan Hanson
Based on the Spectacle app, Copyright (c) 2017 Eric Czarny eczarny@gmail.com

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Varsayılan kısayollar, geçiş kolay olsun diye Magnet ve Rectangle ile aynıdır. Magnet’in kodu veya görselleri kullanılmamıştır; Window Studio’nun Magnet ile bir ilgisi yoktur.

The default shortcuts match those of Magnet and Rectangle to make switching easy. No code or artwork of Magnet is used, and Window Studio is not affiliated with it.

## Rust paketleri · Rust crates

Sürümler [Cargo.lock](Cargo.lock) dosyasından, lisans ifadeleri paketlerin yayımlanan `Cargo.toml` dosyalarından alınmıştır.

| Paket · Crate | Sürüm · Version | Lisans · License |
| --- | --- | --- |
| [bitflags](https://docs.rs/crate/bitflags/2.13.2/source/) | 2.13.2 | `MIT OR Apache-2.0` |
| [block2](https://docs.rs/crate/block2/0.6.2/source/) | 0.6.2 | `MIT` |
| [dispatch2](https://docs.rs/crate/dispatch2/0.3.1/source/) | 0.3.1 | `Zlib OR Apache-2.0 OR MIT` |
| [libc](https://docs.rs/crate/libc/0.2.192/source/) | 0.2.192 | `MIT OR Apache-2.0` |
| [objc2](https://docs.rs/crate/objc2/0.6.5/source/) | 0.6.5 | `MIT` |
| [objc2-app-kit](https://docs.rs/crate/objc2-app-kit/0.3.2/source/) | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` |
| [objc2-application-services](https://docs.rs/crate/objc2-application-services/0.3.2/source/) | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` |
| [objc2-core-foundation](https://docs.rs/crate/objc2-core-foundation/0.3.2/source/) | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` |
| [objc2-core-graphics](https://docs.rs/crate/objc2-core-graphics/0.3.2/source/) | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` |
| [objc2-encode](https://docs.rs/crate/objc2-encode/4.1.0/source/) | 4.1.0 | `MIT` |
| [objc2-foundation](https://docs.rs/crate/objc2-foundation/0.3.2/source/) | 0.3.2 | `MIT` |
| [objc2-io-surface](https://docs.rs/crate/objc2-io-surface/0.3.2/source/) | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` |
| [objc2-security](https://docs.rs/crate/objc2-security/0.3.2/source/) | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` |
| [objc2-service-management](https://docs.rs/crate/objc2-service-management/0.3.2/source/) | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` |
| [proc-macro2](https://docs.rs/crate/proc-macro2/1.0.107/source/) | 1.0.107 | `MIT OR Apache-2.0` |
| [quote](https://docs.rs/crate/quote/1.0.47/source/) | 1.0.47 | `MIT OR Apache-2.0` |
| [syn](https://docs.rs/crate/syn/3.0.10/source/) | 3.0.10 | `MIT OR Apache-2.0` |
| [thiserror](https://docs.rs/crate/thiserror/2.0.21/source/) | 2.0.21 | `MIT OR Apache-2.0` |
| [thiserror-impl](https://docs.rs/crate/thiserror-impl/2.0.21/source/) | 2.0.21 | `MIT OR Apache-2.0` |
| [unicode-ident](https://docs.rs/crate/unicode-ident/1.0.27/source/) | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` |

`proc-macro2`, `quote`, `syn`, `thiserror-impl` ve `unicode-ident` yalnızca derleme sırasında çalışır.
