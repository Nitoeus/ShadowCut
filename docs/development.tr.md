# ShadowCut geliştirme

[English](development.md) · **Türkçe** · [README'ye dön](../README.tr.md)

## Hazırlık

1. Visual Studio'nun C++ derleme araçlarıyla [Rust](https://rustup.rs) 1.100 veya üstü.
2. [LLVM](https://github.com/llvm/llvm-project/releases); içindeki `libclang.dll`, FFmpeg'in başlık dosyalarını okur. `LIBCLANG_PATH` değişkenine `bin` klasörünü yazın.
3. FFmpeg. Aşağıdaki komut, ShadowCut'ın kullandığı LGPL derlemesini `third_party` klasörüne indirir, doğrular ve pencerenin onu yalnızca düzenleyiciyle birlikte yüklemesi için hazırlar:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\get-ffmpeg.ps1
```

## Derleme ve test

Testler ve `target` içindeki programlar için FFmpeg `PATH` üzerinde olmalıdır. `SHADOWCUT_PROFILE` verilince kendi ayarlarını, klasörlerini ve hizmetlerini kullanırlar; kurulu ShadowCut'a dokunmazlar:

```powershell
$env:PATH = "$PWD\third_party\ffmpeg\bin;$env:PATH"
$env:SHADOWCUT_PROFILE = 'Test'
cargo test --workspace
cargo build --release
target\release\shadowcut.exe
```

`shadowcut-probe` pencere olmadan kaydeder ve ölçer; tek başına çalıştırılınca komutlarını listeler. Ölçmeden önce diğer kaydedicileri kapatın, çünkü aynı kodlayıcıyı paylaşırlar.

Aşağıdaki komut kurulum dosyasını, taşınabilir sürümü ve doğrulama değerlerini `releases/` klasörüne yazar. [Inno Setup 6](https://jrsoftware.org/isinfo.php) gerekir:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

## Yapı

| Klasör | İçerik |
|---|---|
| `crates/` | Sorumluluklara bölünmüş program |
| `locales/` | İngilizce ve Türkçe bütün metinler; her anahtar iki dosyada da bulunur |
| `assets/` | Simge |
| `scripts/` | FFmpeg'i alma, lisansları toplama ve paketleme |
| `docs/` | Kılavuz ve resimler |

`crates/` içindeki bağımlılıklar yalnızca aşağı doğrudur:

| Bölüm | Sorumluluk |
|---|---|
| `app` | Pencere: kayıt, klip kitaplığı, düzenleyici ve ayarlar |
| `service` | Arka plan: saatin yanındaki simge, kısayollar ve kayıt |
| `probe` | Komut satırından kaydeder ve ölçer |
| `engine` | Görüntü, ses ve kodlamayı kayıt ve tekrar olarak birleştirir |
| `editor` | Klipteki değişiklikleri tanımlar, onlarla oynatır ve dışa aktarır |
| `media` | Video ve sesi okur, çözer, kodlar ve yazar |
| `capture` | Ekranın görüntülerini zamanlarıyla verir |
| `audio` | Uygulamaların ve mikrofonun sesini verir, ses çalar |
| `input` | Oyun öndeyken de çalışan kısayollar |
| `protocol` | Pencere ile hizmet arasındaki mesajlar |
| `config` | Ayarlar ve saklandıkları yer |
| `i18n` | `locales/` metinleri |
| `platform` | Klasörler ve süreçler gibi ortak Windows işleri |

Kayıt ve pencere ayrı programlardır, bu yüzden pencere kapanınca belleği tümüyle boşalır. Adlandırılmış bir kanaldan, her istek ve yanıt için bir satır JSON ile konuşurlar. Tek kodlayıcı hem tekrarı hem kaydı besler.

Düzenleyici klibi hiç değiştirmez; düzenleme, kliplerin bölümlerini gösteren bir parça listesidir. Oynatıcı ve dışa aktarma aynı listeyi izler.

Renkler, boyutlar ve yazı tipleri `crates/app/ui/theme.slint` dosyasındadır.

## Yeni sürüm

Sürümü `Cargo.toml` içinde değiştirin, `Cargo.lock` da değişsin diye `cargo check` çalıştırın, `CHANGELOG.md` dosyasının başına bölümünü ekleyin ve `v1.1.0` gibi bir etiket gönderin. GitHub Actions test eder, derler ve paketleri o bölümü sürüm notu yaparak yayınlar. Program güncellemeyi deponun ve bu dosyaların adından bulur, bu yüzden adları değişmemelidir.
