# ShadowCut kılavuzu

[English](guide.md) · **Türkçe** · [README'ye dön](../README.tr.md)

Pencere istendiği an kapatılabilir: kayıt ve kısayollar, simgesi saatin yanında duran küçük bir hizmetin işidir. O simgenin menüsündeki "Çıkış" her şeyi kapatır.

## Pencere

| Varsayılan kısayol | İşi |
|---|---|
| Alt + F7 | Kaydı başlat veya durdur |
| Alt + F6 | Süren kaydın bu anını işaretle |
| Alt + F8 | Anlık tekrarı kaydet |
| Sağ Ctrl | Konuşmak için basılı tut |

En üstteki satır hem başlık çubuğu hem menüdür: pencereyi taşımak için boş bir yerinden sürükleyin, ekranı kaplatmak için çift tıklayın. Sağında, her sayfada o an neyin çalıştığı yazar. Oraya tıklamak anlık tekrarı kaydeder ya da kaydı durdurur.

- **Kayıt:** en yeni klibi oynatma, kopyalama ve düzenleme düğmeleriyle gösterir. Kaydı başlatır, anlık tekrarı açar, kaydedilen sesleri işaretler ve önceki klipleri listeler. "Değiştir" o kartın ayarlarına götürür. "Sistem"e tıklamak diğer bütün uygulamaların sesini açar veya kapatır.
- **Klipler:** üstte oyunların klasörlerini, altta gün gün klipleri gösterir; süzülebilir ve aranabilir. Resme tıklamak klibi oynatır, makas düzenleyiciyi açar.
  - Fare kartın üstünde durunca klip en çok 30 saniye sessizce oynar.
  - Resimlerdeki renkli işaret tekrarı, kaydı ve kesilmiş klibi ayırır. "Kesilmiş hâli var" yazısı, içinden bir bölüm kesilmiş klipleri gösterir. Bu, NTFS sürücülerde bilinir.
  - "Kesilmişler" kestiklerinizi listeler. Üstündeki "Asıllarını sil", sayı ve boyutu gösterip sorduktan sonra bunların kesildiği klipleri geri dönüşüm kutusuna taşır. Kestikleriniz, favoriler ve taslağı olan klipler kalır.
  - Aramanın yanındaki düğme tarihe, boyuta veya ada göre sıralar; düzenleyicideki liste için de geçerlidir.
  - Yıldız klibi favori yapar, "Favoriler" yalnızca onları gösterir. Klip burada yeniden adlandırılsa veya taşınsa da yıldızı kalır.
  - Bir oyunun klasörü açıkken düğmeler resminin ana rengini alır.
  - Taşımak için klibi bir klasörün üstüne, yeni klasör için artının üstüne sürükleyin. "Geri al" eski yerine döndürür. Başka hiçbir dosyanın üstüne yazılmaz.
  - Kopyasını vermek için klibi pencerenin dışına, örneğin Dosya Gezgini'ne veya bir sohbete sürükleyin.
  - Ctrl + tık veya onay işareti birden çok klip seçer, Shift + tık oraya kadar olanları, Ctrl + A hepsini seçer, Esc bırakır. Seçilenler birlikte taşınır, kopyalanır ve silinir.
  - Klibi basılı tutup fareyi çekmek ya da boş yerden kutu çizmek de birden çok klip seçer. Üstteki çubuk hepsini birden düzenleyiciye ekler, taşır, kopyalar veya siler.
  - Silinen klipler Ctrl + Z veya "Geri al" ile eski klasörüne döner. Bu, pencere açıkken silinen son 20 seferi kapsar.
  - Sağ tık menüsündeki "Küçült" klibin küçük bir kopyasını yazar (HEVC, en çok 1080p ve 60 FPS). Asıl klip kalır.
  - Klasör şeridini basılı tutup sağa sola çekerek kaydırın.
  - Klasörler de aynı şekilde seçilir. Delete, sorduktan sonra içlerindeki klipleri geri dönüşüm kutusuna taşır. İçinde başka dosyalar da olan klasör yerinde kalır.
  - Klibe sağ tıklayarak ya da üç noktasından taşıyın, dosyasını kopyalayın, adını değiştirin, resmini oyunun resmi yapın veya taslağını silin. Son tıklanan klipte F2 adını değiştirir, Ctrl + C kopyalar, Delete sorduktan sonra siler.
  - Klasöre sağ tıklayarak başa sabitleyin, resmini değiştirin, seçin ya da silin.
- **Ayarlar:** solda görüntü, ses, anlık tekrar, kısayollar ve diğerleri listelenir. "Genel" bölümünden canlı önizleme ve oyunun rengi kapatılabilir. Dar pencerede liste, üstte bir simge satırı olur. Ses izlerinin dosyadaki sırasını değiştirmek için noktalarından sürükleyin.
  - Görüntüdeki "Küçük dosya" HEVC ile en çok 15 Mbps kaydeder.
  - "Klipler için sınır" klipler çok yer kaplayınca haber verir. Diskte 5 GB'tan az kalınca da uyarı çıkar. Hiçbir şey kendiliğinden silinmez.
  - Seçtiğiniz bir uygulama açıkken klipte hiç sesi yoksa kaydedince haber verilir.

Başka bir klasör seçilmedikçe videolar, Windows video kitaplığındaki `ShadowCut` klasörüne kaydedilir. Orada her oyunun kendi klasörü vardır; dosya adları `Elden Ring\Elden Ring 2026-12-22 21.15.04 Replay.mp4` gibidir. Tam ekranda oyun yokken kaydedilenler `Desktop` klasörüne gider.

Ayarlar `%APPDATA%\ShadowCut\settings.json` dosyasındadır. Seçilen resimler (`covers`), sabitlenen klasörler, favoriler, görünüm, pencerenin yeri ve yarım kalan düzenlemeler (`drafts`) de aynı klasördedir.

## Oyunların resimleri

Steam'de kurulu oyunlar, Steam'in bu bilgisayarda tuttuğu resmi gösterir. Diğerleri için ShadowCut bir kez Steam mağazasına, sonra VALORANT gibi oyunları da bilen Microsoft mağazasına sorar ve resmi `%LOCALAPPDATA%\ShadowCut\game-pictures` klasöründe saklar. Yalnızca oyunun adı veya oradaki numarası gönderilir, oluşturduğunuz klasörlerin adı asla gönderilmez. Her bağlantıda olduğu gibi mağazalar IP adresinizi görür. Genel ayarlardaki "Oyun görsellerini internetten getir" bunu kapatır. Sizin seçtiğiniz resim her zaman önce gelir.

## Oyunun üstündeki bildirimler

Sağ üst köşedeki küçük bildirim kaydın başladığını, kaydın veya tekrarın kaydedildiğini ve bir anın işaretlendiğini haber verir. Tıklamaları engellemez ve videoda görünmez. Windows'ta animasyonlar kapalı değilse kayarak girer ve çıkar. Özel tam ekran kullanan oyunlar üstünü örter. Genel ayarlardaki "Ekran bildirimleri" bunu kapatır; o zaman Windows'un kendi bildirimleri kullanılır.

## Klip izleme

Klibin resmine tıklamak onu düzenleyici olmadan, kendi sayfasında oynatır. Üstteki düğmeler siler, klasörde gösterir, dosyasını kopyalar veya düzenleyiciyi açar. Ses düzeyi yalnızca ShadowCut'ta duyduğunuzu değiştirir, dosyayı değiştirmez. Zaman çubuğu farenin altındaki anı küçük bir resimle gösterir; çarpanlı düğme klibi yavaş veya hızlı oynatır. Çubuğun üstündeki turuncu işaretler, kayıt sırasında işaretlenen anlardır. Tıklayınca oraya gidilir.

İşaretler video dosyasının içinde durur, bu yüzden dosya taşınsa veya adı değişse de kalır. Bunun için NTFS sürücü gerekir. Dosya internete yüklenince veya gönderilince kaybolurlar.

"Bir bölümünü kes" çubuğa iki tutamak koyar. "Kes ve kaydet" aradaki bölümü yeni bir dosyaya yazar, özgün klip olduğu gibi kalır. Nasıl yazılacağını üç seçim belirler:

- **Kayıpsız** görüntüyü aynen kopyalar ama en çok bir saniye erken başlayabilir. **Tam yerinden** seçtiğiniz anda başlar ve gerekirse görüntüyü yeniden kodlar.
- **FPS:** olduğu gibi ya da en çok 60 veya 30.
- **Boyut:** olduğu gibi ya da Discord gibi yerler için 10, 25 veya 50 MB'ın altında. Bu, kaliteyi ve gerekirse çözünürlüğü düşürür. Klip için çok küçük olan boyutlar seçilemez.

FPS veya boyut değişince görüntü yeniden kodlanır, bu yüzden kayıpsız olamaz. İlk iki seçim hatırlanır.

| Tuş | İşi |
|---|---|
| Boşluk | Oynat veya duraklat |
| Sol, Sağ | Beş saniye geri veya ileri |
| Page Up, Page Down | Önceki veya sonraki klibi oynat |
| F veya çift tık | Tam ekran |
| I, O | Burada başlayan veya biten bir bölüm kes |
| E | Düzenleyiciyi aç |
| Ctrl + C | Dosyayı kopyala |
| Delete | Sorduktan sonra klibi sil |
| Esc | Tam ekrandan çık veya geri dön |

## Klip düzenleme

Klipteki makas düzenleyiciyi açar. Solda klasörler durur, açık olan klip işaretlidir ve her klibin boyutu yazar. Fare bir klibin üstünde durunca yanında büyük bir önizleme sessizce oynar. Açmak için bir klibe tıklayın; başka klasöre taşımak için klasöre, sona eklemek için zaman çizelgesine sürükleyin. Sağ tık menüsündeki "Timeline'a ekle" de sona ekler. "Oynat"ın yanındaki düğmeler aynı listenin önceki ve sonraki klibine gider, "Klibi sil" açık olanı sorduktan sonra geri dönüşüm kutusuna taşır.

Listenin üstündeki "Klipler" kayıtları ve tekrarları, "Kesilenler" onlardan kestiklerinizi gösterir.

Listede bir klibi tutup yukarı veya aşağı çekmek yoldaki klipleri seçer; liste kenarlarda kendiliğinden kayar. Ctrl + tık tek klip ekler, Shift + tık oraya kadar hepsini seçer, Esc bırakır. Listenin altındaki düğmeler seçilenleri zaman çizelgesine ekler, taşır, kopyalar veya siler. Klip seçiliyken Delete de onları siler.

Videoyu doğrudan önizlemede ayarlayın: tekerlek farenin olduğu yere yakınlaştırır, sürükleme taşır, çift tık tümünü gösterir. Bu, oynatma çizgisindeki parçayı ya da seçiliyse yakınlaştırma anını değiştirir.

Sağ üstteki dişli, seçili olanın özelliklerini önizlemenin yanında gösterir. Bölümler adlarına tıklanınca açılıp kapanır:

- **Konum ve boyut:** resmin büyüklüğü, görünen yeri, çeyrek dönüşler ve çevirme.
- **Renk:** hazır renkler ya da kendi parlaklık, kontrast, doygunluk ve sıcaklık ayarınız.
- **Yakınlaştırma anı:** bir süreliğine yaklaşır: ne kadar, nereye, ne zaman ve ne kadar uzun. Zaman çizelgesindeki çubuğu sürüklenebilir ve iki ucundan çekilebilir.
- **Geçiş:** görüntü karanlıktan açılır veya sonunda kararır.
- **Ses:** ses düzeyi ve ne kadar yavaş başlayıp biteceği.

Birden çok parça seçerseniz hepsi birlikte değişir. Yeni klip önizlemedeki gibi görünür. Görüntüyü değiştiren her şey yeniden kodlama gerektirir, yani kayıpsız olmaz.

Kaydırıcıyı çekin veya sayı yazın. Yanındaki ok olağan değere döndürür. Pencere panel için çok darsa en önemli iki kaydırıcı zaman çizelgesinin üstünde görünür.

Klasörlerin, özelliklerin veya zaman çizelgesinin yanındaki boşluğu çekerek bu bölümleri büyütüp küçültün. ShadowCut boyutları hatırlar; boşluğa çift tıklamak olağan boyuta döndürür.

Zaman çizelgesi görüntüyü ve her sesi parçalar hâlinde gösterir:

- **Böl** oynatma çizgisindekini ikiye ayırır. Yanındaki iki düğme çizginin solunu veya sağını bir sonraki kesime kadar siler.
- **Taşıma:** parçayı sürükleyin. Görüntüler hep boşluksuz sıralanır; diğerleri yer açar ve parçanın geleceği yeri bir çizgi gösterir.
- **Kısaltma ve uzatma:** kenarı çekin. Parça, kaydının tamamına kadar yeniden uzayabilir; kesmekle hiçbir şey kaybolmaz.
- **Birden çok parça seçme:** Ctrl + tık ya da boş yerden (veya Shift ile her yerden) kutu çizme.
- **Sağ tık** geri kalan her şeyi içeren menüyü açar: kopyala, yapıştır, çoğalt, sustur, yavaşça başlat veya bitir, tekrar tekrar oynat, yalnızca seçileni tut.

Sesler görüntüyü izler. "Bağlı" düğmesi onları ayırır; o zaman ses tek başına taşınır ve kısaltılır. Seçili bir ses her zaman tek başına bölünebilir, silinebilir, açılıp kısılabilir. Üstündeki iki yuvarlak tutamak ne kadar yavaş başlayıp biteceğini belirler. Görüntünün bitişinden sonraki sesler koyu görünür ve dışa aktarılmaz.

Kayıt sırasında işaretlenen anların zaman çizelgesinin üstünde turuncu işareti vardır. Tıklayınca oraya gidilir.

Kenarlar yakındaki kenarlara ve oynatma çizgisine yapışır. "Mıknatıs" bunu kapatır, Alt ise yalnızca o an için kapatır. Sağdaki kaydırıcı zaman çizelgesini büyütür, "Sığdır" yeniden hepsini gösterir.

Soldaki etiketler sesin tamamını değiştirir: düzeyi, susturma ve yeni dosyayı değiştirmeden tek başına dinlemek için kulaklık. Sırayı değiştirmek için noktalarından sürükleyin; yeni dosyadaki izlerin sırası da budur.

"Yakınlaştır" görüntüyü çizgiden başlayarak üç saniye büyütür. Görüntü satırındaki mavi çubuk yakınlaştırmadır ve parçasıyla birlikte taşınır. "Klip ekle" başka bir kliple devam eder; görüntünün boyutunu ilk klip belirler, biçimi farklı olanların kenarları siyah kalır. Kamera, o anki görüntüyü PNG olarak oyunun kliplerinin yanına kaydeder.

"Müzik ekle" bir MP3, WAV, M4A, FLAC, OGG, OPUS veya WMA dosyasını oynatma çizgisinden başlatır; dosyaları pencereye bırakmak da aynısını yapar, videolar ise sona eklenir. Müziğin kendi satırı vardır ve her ses gibi taşınır, bölünür ve kısılır ama hiçbir görüntüye bağlı değildir: video parçaları silinince yerinde kalır. Dosyanın kendisi kopyalanmaz. Taşınır veya silinirse taslak yine açılır ve neyin eksik olduğunu söyler.

Değişiklikler kendiliğinden taslak olarak saklanır, böylece başka gün devam edilebilir. Geri almak o zaman özgün klibe kadar döner. Dışa aktarınca taslak biter.

Zaman çizelgesinin üstünde yeni dosyanın tahmini boyutu yazar ve düzenledikçe değişir.

"Dışa aktar" hemen oyunun klasörüne yeni bir dosya yazar, özgün klip olduğu gibi kalır. Bu sırada başka bir klibi düzenleyebilirsiniz: yenileri sıraya girer, en alttaki çubuk ilerlemeyi gösterir ve durdurur. Sıradaki klipler o zamana kadar silinemez, taşınamaz. Yanındaki "Seçenekler" nasıl yazılacağını belirler ve hatırlanır:

- **Görüntü:** kayıpsız hızlı kopya (varsayılan; parçalar en çok bir saniye erken başlayabilir) ya da tam kestiğiniz yer. Yakınlaştırılmış ve farklı kliplerden gelen parçalar hep yeniden kodlanır.
- **Hazır ayar:** "Özgün" hiçbir şeyi değiştirmez, "Paylaşım" H.264, "Küçük" HEVC kullanır; ikisi de en çok 1080p ve 60 FPS. "Özel" aşağıda sizin seçtiklerinizdir.
- **Codec, bit hızı ve türü:** klipteki gibi ya da 2-60 Mbps ile H.264 veya HEVC, değişken veya sabit. Tahmini boyut en altta görünür.
- **Dosya boyutu:** olduğu gibi ya da en çok 10, 25 veya 50 MB. Bütün sesler o zaman tek izdedir, codec ve bit hızı kendiliğinden seçilir.
- **Çözünürlük ve FPS:** olduğu gibi ya da en çok 1440p, 1080p, 720p veya 480p ve 120, 60 veya 30 kare. Görüntü yeniden kodlanır, hiç büyütülmez.
- **Ses:** paylaşmak için hepsi tek izde ya da düzenlemeye devam etmek için her biri kendi izinde.

"Yalnızca ses" seçilince bunun yerine MP3, M4A veya kayıpsız WAV yazılır: hepsi birlikte ya da her ses için ayrı dosya.

| Tuş | İşi |
|---|---|
| Boşluk | Oynat veya duraklat |
| Page Up, Page Down | Önceki veya sonraki klibi aç |
| Shift + Delete | Sorduktan sonra açık klibi sil |
| S | Oynatma çizgisinden böl |
| Q, W | Çizginin solunu veya sağını sil |
| Delete | Seçili parçaları sil |
| Ctrl + C, X, V, D | Kopyala, kes, yapıştır, çoğalt |
| Ctrl + tık, Shift + sürükle, Ctrl + A | Birden çok parçayı, kutuyla ya da hepsini seç |
| K, N | Seslerin bağını veya mıknatısı aç, kapat |
| Alt + sürükle | Kenarlara yapışmadan taşı |
| L | Seçimi tekrar tekrar oynat |
| Z | Oynatma çizgisinde yakınlaştır |
| P | O anki görüntüyü kaydet |
| I, O | Klibi burada başlat veya bitir |
| Sol, Sağ | Bir kare, Shift ile bir saniye geri veya ileri |
| Yukarı, Aşağı | Önceki veya sonraki parçaya git |
| Home, End | Başa veya sona git |
| Ctrl + Z, Ctrl + Y | Geri al, yinele |
| Ctrl + fare tekerleği | Zaman çizelgesini büyüt; Shift ile tekerlek kaydırır |
| Shift + Z | Bütün zaman çizelgesini göster |
