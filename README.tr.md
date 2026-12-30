<div align="center">
  <img src="assets/icon.png" alt="" width="96" height="96" />
  <h1>ShadowCut</h1>
  <p><strong>Windows 11 için anlık tekrarlı ekran kaydedici ve klip düzenleyici.</strong></p>
  <p>Az önce olanı tek tuşla kaydedin, her uygulamanın sesi ayrı izde kalsın,<br />klibi de aynı programda kesin.</p>
  <p>
    <a href="https://github.com/Nitoeus/ShadowCut/releases/latest"><strong>İndir</strong></a> ·
    <a href="docs/guide.tr.md">Kılavuz</a> ·
    <a href="CHANGELOG.md">Sürüm geçmişi</a> ·
    <a href="LICENSE">GPL-3.0</a>
  </p>
  <p><a href="README.md">English</a> · <strong>Türkçe</strong></p>
</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-tr-dark.png" />
    <img src="docs/images/hero-tr-light.png" alt="ShadowCut klipleri ve oyunların listesi" width="1000" />
  </picture>
</p>

> **NVIDIA ekran kartı** (NVENC destekli) ve Windows 11 gerekir. Diğer ekran kartları desteklenmez.

## Neler yapar

### Kaydeder, geri sarar

Bir tuşla kayda başlayın ya da anlık tekrar son anları hazır tutsun, olan olduktan sonra kaydedin. Görüntüyü ekran kartı kodlar: H.264 veya HEVC, 240 FPS'ye kadar. Dört hazır kaliteden birini seçip bir dakikanın ne kadar yer tuttuğunu görün ya da her değeri kendiniz ayarlayın.

İşi küçük bir hizmet yapar, bu yüzden oynarken pencere kapalı kalabilir. Kaydedilen klibi köşede çıkan bir bildirim haber verir; bildirim videoda görünmez.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/record-tr-dark.png" />
    <img src="docs/images/record-tr-light.png" alt="En yeni kliple kayıt sayfası" width="900" />
  </picture>
</p>

### Her ses ayrı izde

Oyun, mikrofonunuz, Discord ya da başka bir uygulama ve sistemin geri kalanı ayrı ayrı kaydedilir, her birinin kendi anahtarı vardır. Oyunun sesini kaybetmeden arkadaşlarınızı sonradan susturabilirsiniz. İlk izde bütün sesler birliktedir, böylece her oynatıcı ve site hepsini çalar.

Hangi mikrofonun kaydedileceğini seçebilirsiniz. Mikrofon hep açık olabilir, tuşla açılıp kapanabilir ya da yalnızca tuş basılıyken açılabilir.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/sound-tr-dark.png" />
    <img src="docs/images/sound-tr-light.png" alt="Ayarlarda ses izleri" width="900" />
  </picture>
</p>

### Düzenli klipler

Her oyunun kendi resmiyle ayrı bir klasörü olur. Arayın, sıralayın, favorilere ekleyin, klipleri başka klasöre ya da doğrudan sohbete sürükleyin. Hangisi tekrar, hangisi kayıt, hangisi kesilmiş hemen görün.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/clips-tr-dark.png" />
    <img src="docs/images/clips-tr-light.png" alt="Bir oyunun klipleri" width="900" />
  </picture>
</p>

### Klip düzenleyici

Görüntüyü ve her sesi bölün, taşıyın, kısaltın, birleştirin. Bir ana yakınlaşın, renkleri değiştirin, geçiş ve müzik ekleyin. Kayıpsız, Discord için 10 MB'ın altında ya da yalnızca ses olarak dışa aktarın. Özgün klip hiç değişmez, taslaklar saklanır.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/editor-tr-dark.png" />
    <img src="docs/images/editor-tr-light.png" alt="Görüntü, sesler ve özelliklerle düzenleyici" width="900" />
  </picture>
</p>

Bütün ayrıntılar **[kılavuzda](docs/guide.tr.md)**.

## İndirme

Windows 11 (64 bit) ve NVIDIA ekran kartı gerekir. [Son sürüm](https://github.com/Nitoeus/ShadowCut/releases/latest) sayfasından birini indirin:

| Dosya | |
| --- | --- |
| `ShadowCut-*-Setup.exe` | Kurulum, yönetici izni istemez |
| `ShadowCut-*-Portable.zip` | Taşınabilir, kurulum gerektirmez |

Dosyalar imzalı değildir, bu yüzden Windows SmartScreen uyarı gösterebilir. İndirdiğiniz dosyayı aynı sürümdeki `SHA256SUMS.txt` ile karşılaştırabilirsiniz:

```powershell
Get-FileHash .\ShadowCut-*-Setup.exe
```

## Kullanım

ShadowCut'ı açın, isterseniz **Anlık tekrar**'ı etkinleştirin. Sonra pencereyi kapatıp oynayın:

| Tuş | |
| --- | --- |
| <kbd>Alt</kbd> + <kbd>F7</kbd> | Kaydı başlat veya durdur |
| <kbd>Alt</kbd> + <kbd>F8</kbd> | Anlık tekrarı kaydet |
| <kbd>Alt</kbd> + <kbd>F6</kbd> | Kaydın bu anını işaretle |
| <kbd>Sağ Ctrl</kbd> | Konuşmak için basılı tut |

Tuşlar Ayarlar, **Kısayollar** bölümünden değişir. Klipler, videolarınızın içindeki `ShadowCut` klasörüne kaydedilir. Tamamen kapatmak için saatin yanındaki simgeye sağ tıklayın.

## Güncelleme

ShadowCut, penceresi açılınca ve açık kaldıkça günde bir kez GitHub'da yeni sürüm olup olmadığına bakar ve yalnızca haber verir. Siz **Güncelle** düğmesine basmadan hiçbir şey indirilmez; kurulum dosyası çalıştırılmadan önce SHA-256 değeriyle doğrulanır. Taşınabilir sürüm bunun yerine indirme sayfasını açar.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/update-tr-dark.png" />
    <img src="docs/images/update-tr-light.png" alt="Hakkında sayfasında yeni sürüm" width="640" />
  </picture>
</p>

## Güvenlik ve gizlilik

- Hesap ve izleme yoktur. Videolarınız bilgisayarınızdan çıkmaz.
- ShadowCut internete iki iş için bağlanır: GitHub'da güncelleme aramak ve bilgisayarınızda resmi olmayan oyunların resmini Steam ve Microsoft mağazalarından istemek. Yalnızca oyunun adı veya oradaki numarası gönderilir. Resimler Ayarlar, **Görünüm** bölümünden kapatılabilir.
- Oyunların içine hiçbir şey yüklenmez. Görüntüyü ve sesi Windows'un kendisi verir.
- Yalnızca seçtiğiniz kısayol tuşlarının durumu okunur. Yazdıklarınız kaydedilmez.
- Anlık tekrar, son anları bilgisayarınızdaki geçici bir dosyada tutar.
- Ayarlar ve taslaklar `%APPDATA%\ShadowCut` klasöründe kalır; **şifrelenmez**.

## Derleme

MSVC derleme araçlarıyla [Rust](https://rustup.rs), LLVM ve [Inno Setup 6](https://jrsoftware.org/isinfo.php) gerekir. Adımlar [ShadowCut geliştirme](docs/development.tr.md) sayfasındadır.

## Lisans

[GNU GPL v3.0](LICENSE) — © 2026 Nitoeus.

ShadowCut, LGPL ile [FFmpeg](https://ffmpeg.org) ve GPL ile [Slint](https://slint.dev) kullanır. Bütün parçaların lisansları her indirmenin `licenses` klasöründedir.
