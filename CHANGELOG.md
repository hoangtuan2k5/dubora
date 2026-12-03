# Nhật ký thay đổi

Tài liệu này ghi lại những thay đổi đáng chú ý của Dubora.

Nội dung được trình bày theo [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
và dự án tuân theo [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Quy trình phát hành Windows đọc **mục phiên bản có số mới nhất** bên dưới để
đặt thẻ GitHub Release (`vMAJOR.MINOR.PATCH`) và lấy ghi chú phát hành. Thêm
mục phiên bản mới khi muốn phát hành; mục `## [Chưa phát hành]` được bỏ qua.

## [Chưa phát hành]

## [4.3.3] - 2026-12-03

### Fixes

- Improve the subtitle translation prompt and adapt batch sizes to model limits.

## [4.3.2] - 2026-12-02

### Fixes

- Show when live voice generation is complete and allow saving the dubbed video
  immediately without interrupting playback.

## [4.3.1] - 2026-12-01

### Fixes

- Reuse cached VieNeu Turbo model files, recover incomplete downloads, and report
  stalled model startup.

## [4.3.0] - 2026-12-01

### Tính năng mới

- Cho phép nạp sẵn VieNeu Turbo, dùng lại model giữa các video và giải phóng
  bộ nhớ sau 5–60 phút không có tác vụ lồng tiếng.

### Sửa lỗi

- Hướng dẫn Gemini và các model OpenAI-compatible giữ thuật ngữ kỹ thuật bằng
  tiếng Anh theo ngữ cảnh khi dịch phụ đề.

## [4.2.3] - 2026-12-01

### Sửa lỗi

- Cô lập Python của VieNeu Turbo khỏi các gói Python cài riêng của người dùng,
  tránh xung đột thư viện khi nạp model, và hiển thị nguyên nhân lỗi chi tiết hơn.

## [4.2.2] - 2026-12-01

### Sửa lỗi

- Cài thẳng runtime VieNeu Turbo vào thư mục đích và đánh dấu bằng `.ready`
  thay vì đổi tên thư mục tạm, tránh lỗi `Access is denied (os error 5)` trên
  Windows khi phần mềm bảo mật giữ khóa file.

## [4.2.1] - 2026-12-01

### Sửa lỗi

- Thử lại bước hoàn tất cài đặt runtime VieNeu Turbo khi Windows tạm khóa
  thư mục (`Access is denied` / `os error 5`).

## [4.2.0] - 2026-12-01

### Tính năng mới

- Thêm VieNeu Turbo chạy trên GPU NVIDIA với 25 giọng, nghe thử có sẵn và
  batch 8–64 (mặc định 8). Lần đầu tải runtime Python/PyTorch CUDA và model riêng.
- Nghe thử ngay 11 giọng VieNeu Nano bằng các mẫu được tạo sẵn.

### Sửa lỗi

- Quét lại thư viện ba lần sau khi tải video YouTube thành công.

## [4.1.1] - 2026-11-30

### Sửa lỗi

- Giảm lỗi `429 Too Many Requests` khi dịch bằng Google Translate miễn phí: thêm endpoint dự phòng `clients5.google.com`, tăng kích thước batch lên 20 câu và giãn cách giữa các lần gọi.

## [4.1.0] - 2026-11-30

### Tính năng mới

- Thêm tùy chọn dịch **Google Translate (Free)** không cần API key trong phần AI dịch (desktop và `--ai-provider google-translate` ở CLI).

## [4.0.0] - 2026-11-30

### Tính năng mới

- Hiển thị số đoạn phụ đề đã dịch, giai đoạn hiện tại và thời gian chờ phản hồi.

### Sửa lỗi

- Dịch phụ đề bằng mô hình Riva Translate qua nhà cung cấp tương thích OpenAI;
  giữ lại các đoạn đã dịch khi dừng và tiếp tục tác vụ.
- Giữ vị trí cuộn khi nhật ký cập nhật và hiển thị đầy đủ trình phát cùng các
  nút điều khiển trên cửa sổ thấp.

### Thay đổi

- Thêm giai đoạn `Translate` vào `Stage` trong API lõi Rust. Mã gọi kiểm tra
  đầy đủ các biến thể cần xử lý thêm giai đoạn này.

## [3.0.0] - 2026-11-30

### Tính năng mới

- Tạo giọng nói trên máy bằng VieNeu Nano, với 11 giọng, giọng yêu thích,
  nghe thử và tùy chọn từ 8 đến 32 bước tạo giọng.

### Thay đổi

- Thay KorvaTTS bằng VieNeu Nano trong thiết lập máy tính; lựa chọn Korva cũ
  được chuyển sang giọng VieNeu mặc định mà không xóa dữ liệu mô hình đã lưu.
- Chỉ tạo bộ cài Windows mới cho máy 64-bit (x64).
- Thay `KorvaConfig` và nhà cung cấp `Korva` bằng `VieNeuConfig` và `Vieneu`
  trong API lõi Rust. Đây là thay đổi không tương thích đối với mã gọi thư viện.

## [2.0.2] - 2026-11-30

### Thay đổi

- Chọn và xóa nhiều video trong thư viện ở dạng danh sách hoặc lưới, và thu gọn
  bảng theo dõi tác vụ.
- Giữ thao tác thư viện gắn với dự án đang hiển thị và bảo vệ việc cập nhật cấu
  hình giữa các cửa sổ.

### Sửa lỗi

- Hiển thị đầy đủ nhãn chất lượng YouTube và sửa phần hiển thị tiến độ.

## [2.0.1] - 2026-11-29

### Thay đổi

- Sắp xếp thiết lập ứng dụng thành bốn mục trong hệ thống điều hướng hiện có.
- Tải trước các đoạn giọng sắp phát để giảm gián đoạn khi xem trực tiếp.

### Sửa lỗi

- Hỗ trợ các phiên bản FFmpeg thay thế tùy chọn `filter_complex_script`.

## [2.0.0] - 2026-11-29

### Tính năng mới

- Tạo giọng nói trên máy bằng KorvaTTS, có thể chọn giọng, số luồng xử lý và
  số bước tạo giọng.
- Xem lồng tiếng trong khi các đoạn giọng đang được tạo, có đệm và lựa chọn lưu
  hoặc dừng.

### Thay đổi

- Theo dõi thiết lập đầu ra để tạo lại video khi đổi nhà cung cấp giọng nói,
  giọng hoặc số bước.
- Yêu cầu thẻ có chữ ký đã được xác minh trước khi phát hành bản Windows.
- Thêm `KorvaConfig` vào `DubConfig` và biến thể `Korva` cho nhà cung cấp.
  Đây là thay đổi không tương thích đối với mã gọi thư viện lõi Rust.

### Sửa lỗi

- Đóng gói FFmpeg và yt-dlp đúng kiến trúc trong bộ cài Windows x86.
- Yêu cầu rõ phản hồi JSON không truyền luồng từ các nhà cung cấp tương thích
  OpenAI.
- Giảm kích thước lô dịch phụ đề và lập kế hoạch lời nói khi kết quả bị cắt
  hoặc thiếu, đồng thời giữ lại phần đã xử lý xong.
- Từ chối chỉ số phụ đề trùng lặp hoặc không mong đợi trong phản hồi của AI.
- Chấp nhận kết quả hợp lệ khi mô hình lồng đầu ra trong các thuộc tính lược đồ.

## [1.0.0] - 2026-11-28

### Tính năng mới

- Chọn mô hình Gemini hoặc nhà cung cấp Chat Completions tương thích OpenAI để
  dịch phụ đề và dùng Natural Voice.
- Cấu hình địa chỉ cơ sở, mô hình và khóa API của nhà cung cấp tương thích
  OpenAI trong thiết lập ứng dụng và CLI Rust.
- Hỗ trợ cập nhật ứng dụng Windows có chữ ký.

### Thay đổi

- Không dùng lại dữ liệu dịch AI, kế hoạch lời nói và bản chỉnh sửa đã lưu khi
  thay đổi nhà cung cấp hoặc mô hình.
- Cập nhật API AI của lõi Rust để nhận cấu hình nhà cung cấp thay cho danh sách
  khóa Gemini. Đây là thay đổi không tương thích đối với mã gọi trực tiếp thư viện.

## [0.2.4] - 2026-11-25

### Thay đổi

- Cập nhật FFmpeg đi kèm lên 9.1 và yt-dlp lên 2026.11.23.
- Thêm liên kết đến mã nguồn gốc trong ghi chú phát hành.

## [0.2.3] - 2026-11-25

### Thay đổi

- Tăng số yêu cầu Azure TTS đồng thời từ bốn lên tám khi không bật Natural Voice.
- Giãn thời điểm thử lại sau khi tạo giọng thất bại.

### Sửa lỗi

- Dùng thời gian phụ đề khi thiếu neo ngữ nghĩa của Natural Voice.

## [0.2.2] - 2026-11-01

Giữ lệnh dựng âm thanh cho video dài trong giới hạn của Windows và tiếp tục xử lý
Gemini sau khi gián đoạn mà không làm lại các lô đã hoàn tất.

### Sửa lỗi

- Trộn tối đa 32 nguồn âm thanh trong mỗi tiến trình FFmpeg và giới hạn độ dài
  lệnh sau khi thêm dấu ngoặc kép.
- Giữ khoảng trống trên dòng thời gian bằng các đoạn PCM không mất dữ liệu,
  chính xác đến từng mẫu, rồi mã hóa MP3 một lần ở cuối.
- Lưu tiến độ các lô dịch và Speech Plan đã kiểm tra, đồng thời loại bỏ dữ liệu
  đã lưu khi ngữ cảnh yêu cầu thay đổi.
- Tiếp tục các lô dịch dự phòng nhỏ mà không chạy lại các lô lớn đã hoàn tất.
- Thử lại lỗi Gemini tạm thời tối đa ba lần, có tôn trọng giá trị `Retry-After`
  được hỗ trợ.

### Thay đổi

- Giữ bản dựng Windows tạm thời trong ba ngày.
- Đưa tệp phát hành vào bản nháp và chỉ công bố sau khi kho mã nguồn bên thứ ba
  đã được rà soát vượt qua bước xác minh.

## [0.2.1] - 2026-09-14

Giữ các tác vụ Natural Voice dày lời thoại trong giới hạn 1,13 lần, căn phụ đề
đi kèm theo trọn câu được đọc và sửa cách đọc GPU, phiên bản.

### Sửa lỗi

- Đọc phiên bản mô hình có dấu chấm như Qwen 3.8 thành `ba chấm tám`, không đọc
  thành ba mươi tám.
- Đọc từng chữ số của mã GPU như RTX 4060 (`bốn không sáu không`).
- Phụ đề `.vi-dub.srt` đi kèm Natural Voice giữ nguyên câu hoàn chỉnh và căn
  thời gian theo lời đọc; chữ hiển thị giữ nguyên IP, URL, đường dẫn và số hiệu
  mô hình.
- Phân bổ phần thời gian dư chưa dùng trong cùng cụm qua các câu đã căn chỉnh để
  câu có lời thoại vượt giới hạn vẫn có thể nằm trong mức 1,13 lần.
- Dời câu kế tiếp để chuyển phần thời gian dư tiếp theo cho câu dày lời thoại;
  không coi lời dẫn thiết lập như `run properly` là neo hành động bắt buộc.
- Cho phép sai số làm tròn 1 ms của bộ mã hóa khiến `speechEnd` vượt nhẹ khoảng
  thời gian được cấp, thay vì làm bộ trộn thất bại.

## [0.2.0] - 2026-08-26

Bản phát hành Natural Voice: giới hạn tốc độ nói tối đa 1,13 lần, vẫn xuất các
bản dựng có thời lượng hợp lệ khi không thể thỏa mãn neo thời gian, và bổ sung
ba giọng Azure được đề xuất.

### Tính năng mới

- Lập kế hoạch lời thoại Natural Voice bằng Gemini, các cụm đồng bộ theo nguồn
  và câu Dragon HD liên tục không neo.
- Giọng đề xuất trong bộ chọn của ứng dụng và hướng dẫn CLI: Florian HD,
  `vi-VN-NamMinhNeural`, `vi-VN-HoaiMyNeural`.
- SSML tùy theo khả năng giọng đọc: ngắt theo mệnh đề, ngữ điệu hành động cho
  giọng neural và `enhancePronunciation` cho giọng HD.
- Thay đổi nhịp đọc ở các khoảng thời gian dư: thay đổi tốc độ với giọng neural,
  chỉ thêm khoảng ngắt với giọng HD.
- Tùy chọn xử lý âm thanh: giảm âm nền gốc, chuẩn hóa hướng tới -17 LUFS và bộ
  lọc thông cao 80 Hz.
- Khôi phục phần đuôi khi khớp khoảng ngắt và làm mờ đầu, cuối trong bộ trộn mà
  không cắt lời thoại.
- Đo và phân bổ phần thời gian dư vào các đoạn trước chưa sử dụng trong cùng cụm.
- Hiển thị cách đọc IP, URL và đường dẫn để lời nói tuân thủ giới hạn tốc độ mà
  phụ đề hiển thị vẫn giữ nguyên.

### Thay đổi

- Giới hạn kéo giãn thời gian là 1,13 lần; P95 1,08 là mục tiêu chất lượng,
  không phải điều kiện chặn.
- Dữ liệu kế hoạch lời nói đã lưu dùng `gemini-speech-plan-v25`.
- Azure SSML có thể tăng tốc tối đa 20% để sửa thời lượng trước khi viết lại
  câu ngắn gọn.

### Sửa lỗi

- Dragon HD không còn dừng toàn bộ tác vụ khi không thể căn thời gian các neo
  ngữ nghĩa.
- Các lô Gemini viết lại câu ngắn gọn sẽ thử lại những phần còn thiếu.
- Khôi phục phần đuôi `nhấn Enter` bị lấy mất để hành động nằm trọn trong khoảng
  thời gian.
- Không còn dừng tác vụ khi phần đuôi hành động lệch nhẹ nhưng bản dựng kiểu
  Caddy vẫn căn chỉnh hợp lệ và bảo đảm thời lượng.
- Loại bỏ các neo bắt buộc sai từ lời bình như `look pretty good`, `Open Router`,
  `I can open`.
- Bỏ qua các khoảng ngắt không hợp lệ thay vì hủy toàn bộ tài liệu.
- Sai lệch làm tròn một mili giây không còn kích hoạt `reviewRequired`.

## [0.1.0] - 2026-07-11

Bản Dubora đầu tiên: dùng chung quy trình Rust, CLI Linux và ứng dụng Windows.

### Tính năng mới

- Quy trình `dubora-core`: làm sạch phụ đề cuộn, Azure TTS, trộn bằng FFmpeg
  rubberband và ghép video sao chép với âm thanh AAC `vie`.
- CLI `dubora` trên Linux hỗ trợ `--force`, `--force-tts`, `--translate` và
  xử lý theo thư mục.
- Ứng dụng Windows Tauri 2 với thư viện, bộ cài NSIS và hướng dẫn sử dụng.
- Danh sách giọng Azure, kiểu nói và cách đọc địa chỉ IPv4/IPv6.
- Dịch phụ đề từ tiếng Anh sang tiếng Việt bằng Gemini.
- Nhập video YouTube với lựa chọn chất lượng và phụ đề dự phòng.
- Tệp phụ đề `.vi-dub.srt` đi kèm video MP4 đã lồng tiếng.
- Trung tâm video có trình phát tích hợp.

### Sửa lỗi

- Làm mới dữ liệu TTS đã lưu khi nội dung thay đổi.
- Cửa sổ dòng lệnh FFmpeg và việc chuyển sang GPU NVIDIA trên Windows.
- Cửa sổ WebView2 bị đen khi lồng tiếng.
- Giữ video YouTube ở dạng MP4 và sửa phụ đề khi nhập.

[Chưa phát hành]: https://github.com/hoangtuan2k5/dubora/compare/v4.0.0...HEAD
[4.0.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v4.0.0
[3.0.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v3.0.0
[2.0.2]: https://github.com/hoangtuan2k5/dubora/releases/tag/v2.0.2
[2.0.1]: https://github.com/hoangtuan2k5/dubora/releases/tag/v2.0.1
[2.0.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v2.0.0
[1.0.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v1.0.0
[0.2.4]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.4
[0.2.3]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.3
[0.2.2]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.2
[0.2.1]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.1
[0.2.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.0
[0.1.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.1.0
