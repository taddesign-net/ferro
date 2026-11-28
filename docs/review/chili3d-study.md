# Tham khảo Chili3D

- **Ngày:** 2026-11-28
- **Trạng thái:** Ghi chép tham khảo (giám đốc đã duyệt việc nghiên cứu). Quyết định của giám đốc về 5 đề xuất (2026-11-28) ở mục 5.
- **Nguồn:** [github.com/xiangechen/chili3d](https://github.com/xiangechen/chili3d), bản clone nông ngày 2026-11-28, chỉ đọc. Bản này có nhiều chú thích tùy biến, có thể là một nhánh hạ nguồn chứ không hẳn bản gốc.

## 0. Giấy phép: chỉ học hành vi

Chili3D dùng **AGPL-3.0**, không ghép được với MPL-2.0 của Ferro. Quy tắc cho mọi team:

- **Không** chép, port hay dịch code, prompt, skill, shader hay test của Chili3D.
- Chỉ lấy *hành vi và UX* đã mô tả bằng lời của ta dưới đây. Ai triển khai thì viết lại từ spec Ferro, không mở mã nguồn Chili3D trong lúc code.
- Bộ giải ràng buộc "garlic" (Rust → WASM) đi kèm Chili3D cũng nằm trong phạm vi này: không đưa vào Ferro.

Chili3D là CAD tham số chạy trên trình duyệt: TypeScript, Three.js, OpenCascade biên dịch sang WASM. Cách làm là cây feature kiểu Fusion/Onshape, còn Ferro là mô hình hóa trực tiếp kiểu SketchUp cộng với phần tử BIM. Vì vậy nên học nhiều nhất ở **snap, tracking, nhập số, camera, AI agent và cách giữ tham chiếu khi dựng lại**. Phần cây feature chỉ học ý, không học cấu trúc.

## 1. Bảng đối chiếu

Ưu tiên: **P1** nên đưa vào wave gần, **P2** khi leaf liên quan được làm, **P3** để tham khảo.

### 1.1 Snap, tracking, nhập số (`core/src/snap`, `step`)

| Tính năng Chili3D | Leaf / phòng Ferro | Ferro có / thiếu | Ý tưởng nên học (hành vi) | Ưu tiên |
|---|---|---|---|---|
| **Object tracking**: dừng chuột 600 ms trên một điểm snap để "nhặt" điểm đó (dừng lại lần nữa thì bỏ). Từ mỗi điểm đã nhặt phát tia ±X/±Y/±Z; cắt tia với tia hoặc với cạnh cho ra điểm snap | drawing-tools, `ferro-snap`; D-60; `docs/tools/README.md` ghi "Missing: hover tracking" | **Thiếu** | Thêm điểm tham chiếu kiểu SketchUp. Chili3D không giới hạn số điểm và chỉ cắt hai tia đầu; Ferro nên giới hạn khoảng 3–5 điểm, bỏ điểm cũ nhất, và xếp hạng giao điểm theo khoảng cách | **P1** (đề xuất 5.1) |
| Gợi ý "suýt trúng": có ứng viên nhưng ngoài 10 px thì vẫn hiện chấm mờ và tô sáng cạnh, nhưng không snap | drawing-tools | Thiếu | Giúp người dùng biết điểm snap ở gần đâu. Rẻ, chỉ là phần hiển thị | P2 |
| Tâm cung/tròn **lộ ra khi rê qua cung** và vẫn snap được trong suốt bước đó | `ferro-snap` `Center` (M7-7.11.9, đã có) | Có snap Center; chưa rõ có giữ chấm tâm sau khi rời cung | Giữ tâm đã lộ cho tới hết lệnh, như SketchUp | P2 |
| Bỏ điểm/cạnh bị che bởi mặt dưới con trỏ (chế độ shaded) | M5-15.6 (đã có: occlusion) | **Có** | Ferro đã có; đối chiếu thêm quy tắc "điểm nằm ở phía thấy được của mặt thì vẫn giữ" | P3 |
| Ưu tiên nguồn snap cố định: điểm của lệnh → object snap → tracking → mặt → mặt phẳng làm việc; nguồn sau chỉ chạy khi nguồn trước trượt | D-60 (points > edges > directions > faces > ground) | **Có**, thứ tự giống | Ý đáng học: **lệnh được góp điểm riêng** (grip, điểm miền) đứng đầu hàng ưu tiên. Ferro có thể cho tool khai báo điểm snap riêng (ví dụ connector MEP, `+` glyph) | P2 |
| Mặt phẳng làm việc nhìn gần như song song với hướng nhìn thì tự thay bằng mặt phẳng hướng về camera, không bao giờ "mất điểm" | drawing-tools `draw_plane` | Cần kiểm | Thêm test góc nhìn suy biến cho `draw_plane` | P2 |
| **Nhập số trong khi snap**: gõ chữ số mở ô nhập; 1 số = khoảng cách theo hướng con trỏ; `a,b,c` = độ lệch theo trục mặt phẳng, **dấu lấy theo phía con trỏ**; `#x,y,z` = tọa độ tuyệt đối | VCB (ADR 0012 §4; `ferro_snap::vcb`) | **Có** 1 số và danh sách; chưa có tọa độ tuyệt đối, chưa lấy dấu theo con trỏ | Thêm hai điều: (a) dấu theo phía con trỏ, để gõ lại đúng số đang hiện là ra đúng điểm; (b) cú pháp tọa độ tuyệt đối. SketchUp dùng `[x,y,z]` cho tuyệt đối và `<x,y,z>` cho tương đối; nên theo SketchUp, không theo `#` | P2 |
| Nhập độ dài dọc đường cong (bước "điểm trên curve": số gõ = chiều dài cung) | M7-7.11.14 (phân tích curve) | Thiếu | Dùng **chiều dài cung thật**. Chili3D chia tham số cho chiều dài, sai với NURBS; Ferro phải tính đúng | P2 |
| Mỗi bước kiểm điểm: trùng điểm tham chiếu hay độ dài 0 thì từ chối và báo "không có điểm hợp lệ" | D-72 tool contract | Có một phần | Thông báo rõ thay vì im lặng | P3 |
| Mũi tên kéo giá trị trên canvas (fillet/chamfer), kích thước pixel cố định, có tooltip | M7-7.11.12 Gumball, M7-20.8 push/pull kéo thả | Thiếu | Tay nắm giá trị trực tiếp cho fillet curve, offset | P2 |
| Không khóa trục bằng phím, không tắt snap tạm thời | ADR 0012 §4 (Shift, mũi tên) | **Ferro hơn** | Không cần học | — |

### 1.2 Chọn, tô sáng, camera, gizmo (`three/`, selection)

| Tính năng Chili3D | Leaf / phòng Ferro | Ferro có / thiếu | Ý tưởng nên học | Ưu tiên |
|---|---|---|---|---|
| Tab xoay vòng các đối tượng chồng dưới con trỏ | `docs/tools/select.md` (đã có) | **Có** | — | — |
| Chọn bằng hình chữ nhật: không phân biệt window/crossing, đối tượng con xét theo tâm hộp bao | M5-10 (window / crossing đã có) | **Ferro hơn** | Không học | — |
| "Lấy lựa chọn sẵn có nếu hợp lệ" ở đầu lệnh (pre-selection) | `docs/tools/curve-edit.md`: "Preselected model lines are not used yet" | **Thiếu** cho công cụ curve | Mỗi lệnh khai báo bộ lọc; lựa chọn đang có mà hợp lệ thì bỏ qua bước chọn | **P1** (gắn vào M7-7.11.x) |
| Chọn đối tượng con theo "vỏ": hỏi mặt/dây/khối thì tìm tổ tiên và tô cả cụm | viewport-render, drawing-tools | Có hover mặt | Ý tưởng cho chọn loop/chuỗi cạnh | P3 |
| Hover và chọn dùng cùng màu xanh, không có outline màn hình | M5-10 (màu chọn đã có) | **Ferro hơn** | Bài học ngược: **giữ màu hover khác màu chọn** | — |
| Tâm xoay = tâm hộp bao của lựa chọn, nếu không có thì của vật dưới con trỏ | viewport-render (`pivot`) | Có pivot | Thứ tự rơi ngược (lựa chọn → vật dưới con trỏ → target) là mặc định tốt khi không trúng mặt | P3 |
| Zoom về con trỏ, bước zoom tỉ lệ khoảng cách tới mặt dưới con trỏ (chậm lại gần vật), pan tỉ lệ khoảng cách | `app_settings.rs` (zoom về con trỏ: có) | Có zoom về con trỏ; cần kiểm bước tỉ lệ khoảng cách | Bước zoom theo khoảng cách tới **điểm trúng**, không theo target, để zoom vào chi tiết nhỏ ở xa không bị vọt qua | P2 |
| Hoạt cảnh camera 500 ms ease-in-out; lệnh mới giữa chừng **nối tiếp từ tư thế hiện tại**; người dùng chạm chuột thì hủy hoạt cảnh | M7-3 view cube, M6-5 zoom window | Cần kiểm | Ba quy tắc này áp cho View Cube, Zoom Extents, "zoom tới phần tử" của AI panel | P2 |
| Nháy đúp nút giữa = fit có hoạt cảnh | M5-11 keymaps | Cần kiểm preset | Thêm vào preset Revit/SketchUp nếu thiếu (Revit có) | P3 |
| Năm hồ sơ chuột (Revit, SolidWorks, Blender, Creo, mặc định), mỗi hồ sơ có bộ phím tắt riêng | M5-11 (preset SketchUp / Revit / Ferro), M7-3.2 `OrbitStyle` | Có 2–3 preset | Gộp kiểu điều hướng và phím tắt thành **một hồ sơ** cho dễ chọn | P3 |
| Gizmo trục dạng 2D (bi X/Y/Z), kéo trên gizmo để xoay | M7-3 View Cube | **Ferro hơn** (cube có cạnh và góc) | Ý nhỏ: kéo trên cube để xoay nhanh hơn 4× | P3 |
| Cảm ứng: 2 ngón pan/zoom, 3 ngón xoay | viewport-render | Thiếu | Trackpad macOS: pinch zoom, hai ngón pan | P3 |

### 1.3 Parametric: sketch, feature, chương trình (`parametric/`)

| Tính năng Chili3D | Leaf / phòng Ferro | Ferro có / thiếu | Ý tưởng nên học | Ưu tiên |
|---|---|---|---|---|
| **Giữ tham chiếu qua lần dựng lại**: id mặt/cạnh lấy từ lịch sử kernel; mảnh vỡ mang tập id của mọi nguồn, "trùng" khi chung một thành phần; không có tên vị trí dự phòng. Không khớp id thì so **dấu vân tay hình học** (tâm, diện tích, pháp tuyến), chỉ nhận khi có một ứng viên rõ ràng, hòa thì báo "mơ hồ, chọn lại" | D-25 (id topo + lineage), M5-16 kernel, M5-17 corpus, M5-19 Problems panel | Có id + lineage; **thiếu tầng dự phòng hình học và luật "mơ hồ thì báo"** | (a) Lấp chỗ trống lịch sử: kernel không báo mặt đi qua nguyên vẹn thì ghép theo dấu vân tay, chỉ ghép khi có người thắng rõ. (b) Cạnh giữa mặt A và B mang một tên nguyên tử "A·B". (c) Chọn trên một mảnh đã tách thì không lan sang mảnh khác. (d) Sau mỗi lần dựng lại thành công, ghi lại tham chiếu đã khớp ("re-anchor"). (e) Bộ test "id vàng" | **P1** (đề xuất 5.2) |
| Mất một trong nhiều đầu vào: vẫn dựng từ phần còn lại, hàng hiện "Thiếu đầu vào #n", giữ tham chiếu cũ để khôi phục | M5-19 (`exact` / `unverified`, không tự gắn lại) | Kế hoạch có | Phân biệt **cảnh báo** (mất một phần) với **lỗi** (dừng chuỗi). Lỗi thì khung nhìn giữ kết quả thành công cuối, không hiện nửa chừng | P1 (vào M5-19) |
| Phiên "Chọn lại": lùi mô hình về trạng thái ngay trước feature, chọn lại, xem trước toàn chuỗi, cả phiên là một bước undo | M5-19 (gợi ý sửa), M7-11.13 `drive` | Thiếu | Áp cho quan hệ Ferro bị đứt (host mất, `drive` mất, kích thước mất tham chiếu): nút "Chọn lại" trong Problems panel | P2 |
| Tham chiếu ngoài trong sketch: chiếu cạnh mô hình lên mặt phẳng sketch; mất nguồn thì tô đỏ và **dựng tiếp bằng hình học đóng băng lần cuối** | M7-7.3.15 (family editor), D-54 | Thiếu | Cùng hành vi cho mặt phẳng tham chiếu trong family và quan hệ `drive` | P2 |
| Bộ giải sketch: 5 kết quả (Ok, thiếu ràng buộc, xung đột, phân kỳ, kẹt); thanh trạng thái "DOF: n" / "Đủ ràng buộc"; tô **xanh dương phần còn tự do** | D-54 (bộ giải đầy đủ chỉ trong sketch và family editor), M7-7.3.15 | Thiếu | Hiện DOF và tô màu phần tự do. DOF phải tính từ chẩn đoán mới, không lấy từ hạng ma trận đệm | P2 (đề xuất 5.4) |
| "Tìm thủ phạm": thử xóa từng ràng buộc (ngân sách 64), báo "xóa MỘT trong #2, #5" | M7-7.3.15, M7-7.3.16 Flex test | Thiếu | Gợi ý sửa cụ thể thay vì "xung đột" chung chung | P2 |
| Kích thước **driven** tự động: đặt một kích thước thừa thì nó thành kích thước tham khảo (trong ngoặc), không hỏi giá trị | M6-2, M7-7.13 dimensions, M7-7.3.15 | Thiếu | Áp cho kích thước family và kích thước Revit-style: thừa thì thành tham khảo, không báo lỗi | P2 |
| Mọi thao tác sketch (trim, offset…) chạy trên bản chụp; hỏng lời giải thì khôi phục cả sketch và nói rõ công cụ nào gây ra | `Transaction` (đã có) | **Có** về nguyên tắc | Câu báo lỗi nêu tên công cụ | P3 |
| Tự suy ràng buộc khi vẽ: 8 px cho điểm, 5° cho ngang/dọc; không suy trùng lặp, không suy lên chính nó | `ferro-snap` (10 px), M7-7.3.15 | Có suy luận snap; chưa thành ràng buộc lưu lại | Danh sách luật "không suy" đáng giữ khi family editor lưu ràng buộc | P3 |
| Mảng sketch là định nghĩa sống, xóa một bản sao để lại lỗ cố định (chỉ số ổn định) | Array (`docs/tools/array.md`), M7-7.11 | Có array | **Chỉ số bản sao ổn định khi bỏ bớt**, để id phần tử sinh ra không đổi | P2 |
| Biến tài liệu: chỉ được tham chiếu hàng phía trên nên không có vòng; kiểm đơn vị; biểu thức sai vẫn lưu và tô đỏ; mỗi lần sửa là một undo | M6-9 công thức có đơn vị, M5-3 tham số có kiểu | Thiếu | Lưu **chuỗi biểu thức**, không lưu số đã tính. Biến bị thiếu dùng để ẩn (suppress) thì *không ẩn gì*: gõ nhầm không bao giờ được làm mất hình | P1 khi làm M6-9 |
| Hole wizard: thường / counterbore / countersink, preset M3–M20 | M6-11 catalog wizard (TCVN) | Kế hoạch có | Mẫu UI preset theo bảng tiêu chuẩn | P3 |
| Press-pull một cửa: profile → extrude (thả trong khối = cắt, chạm = nối, không chạm = khối mới); mặt phẳng → offset; mặt do fillet → sửa bán kính; cạnh → dương là fillet, âm là chamfer | `docs/tools/push-pull.md`, M7-20.8 | Có push/pull SketchUp | Ý hay: **kéo mặt do một thao tác sinh ra thì sửa tham số của thao tác đó** (kéo mặt cong của fillet = đổi bán kính). Áp cho phần tử BIM: kéo mặt trên tường = đổi chiều cao (đã có ý trong M7-7.3.15 "semantic push / pull") | P2 |
| Thanh lùi lịch sử (rollback bar), xem dựng lại từng bước | Không áp dụng trực tiếp (Ferro không có cây feature) | — | Xem mục 4 | — |

### 1.4 AI (`ai/`)

| Tính năng Chili3D | Leaf / phòng Ferro | Ferro có / thiếu | Ý tưởng nên học | Ưu tiên |
|---|---|---|---|---|
| **Hoàn tác theo lượt chat**: mỗi lượt người dùng ghi vị trí stack undo; nút trên tin nhắn undo về đó và cắt bản ghi chat cho khớp | M7-10 AI panel; journal có actor | **Thiếu** | Nút "Hoàn tác lượt này" trên tin nhắn người dùng. Mọi thay đổi của agent đã là một undo step có actor, nên làm được rẻ | **P1** (đề xuất 5.3) |
| Nén ngữ cảnh bằng nhật ký: lượt cũ bị cắt được gấp vào nhật ký văn bản có giới hạn (dựng gì, lỗi gì, quyết định gì; bỏ các lần đọc vì đọc lại được) | M7-10.4 (giữ lịch sử hợp lệ), M7-10.9 mô hình nhỏ | Thiếu | Rất hợp với mô hình cục bộ Qwen 4B/9B: cửa sổ nhỏ, cần tóm tắt theo loại công cụ | P1 |
| "Cổng ảnh tham chiếu": có ảnh đính kèm thì giữ lệnh dựng đầu tiên, gọi riêng một lượt mô hình không công cụ để mô tả ảnh, rồi mới dựng | M7-10.3 (đính kèm ảnh) | Thiếu | Thử nghiệm đáng làm. Họ đo được rằng mô hình đang lên kế hoạch dựng thì hay "soi gương" ảnh | P2 |
| Ảnh chụp nhiều góc trong một lần (iso, trước, trên…, cùng phép chiếu), xong trả camera về chỗ cũ | Capture view (M7-10.3); MCP chưa có | Thiếu trên MCP | Công cụ MCP `capture_views` để agent ngoài tự kiểm hình; đây là MCP tool mới, cần đặt tên theo `verb_noun` qua glossary | P2 |
| `click_view(x, y)` theo tọa độ chuẩn hóa của ảnh chụp gần nhất, trả về mặt/cạnh trúng và chỉ số dùng ngay cho fillet | `get_selection` / `select_elements` | Thiếu | Cho agent "chỉ vào ảnh" để lấy tham chiếu topo | P3 |
| Công cụ đọc ribbon để agent chỉ người dùng **nút nằm ở đâu, phím tắt gì** (không bấm hộ) | ADR 0022 registry (M7-17) | Thiếu tool | Registry đã có đủ dữ liệu; thêm tool chỉ đọc kiểu "lệnh X nằm ở tab nào, nhóm nào, phím gì" | P2 |
| Skill tải theo nhu cầu (hướng dẫn app, API mô hình, công thức, khôi phục lỗi); app-guide ghép lúc chạy, thay tên lệnh bằng nhãn theo ngôn ngữ và phím tắt đang dùng | M7-10.9 (≤16 tool mỗi tin), plugin ADR 0009 | Có chọn tool theo từ khóa | Tài liệu tham chiếu dài để **ngoài** prompt thường trú, tải khi cần; plugin góp thêm mục hướng dẫn | P2 |
| Công cụ chỉ được **thêm vào cuối** danh sách để giữ cache tiền tố prompt | ai-agents | Cần kiểm | Thêm luật này vào team doc ai-agents | P2 |
| Vòng lặp agent: tối đa 100 vòng; lệnh trong một lô chạy tuần tự; "nhắc tiếp" khi output bị cắt, payload rỗng, hoặc mô hình chỉ kể sẽ làm mà không làm (lời nhắc không bao giờ giống sự đồng ý của người dùng) | M7-10.4, M7-10.9 | Có một phần | Ba loại nhắc tự động, có giới hạn số lần | P2 |
| Toàn bộ chương trình (`run_program`) chạy trong một transaction; lỗi thì rollback và nêu op nào hỏng; tham chiếu op trước bằng id | `run_python` (M5-14.4, một undo step, all-or-nothing) | **Có** (Python) | Ferro đã có. Ý thêm: kết quả trả `created` / `removed` / `results` có cấu trúc | P3 |
| Danh mục khả năng **sinh tự động** từ giao diện kernel, có test "file sinh ra không cũ" | `ferro-mcp --tools-json` = `tools/list` (M5-14) | **Có** tương đương | — | — |
| Cầu nối MCP qua WebSocket localhost; tab thứ hai giành cầu thì tab cũ dừng hẳn, không giành qua lại | Ferro Link | Có | Mã đóng kết nối "đã bị phiên khác chiếm" là kết thúc, không thử lại | P3 |
| Hộp `ask_user` (một câu hỏi, nút lựa chọn, chạy dừng tới khi trả lời); giấu khỏi agent ngoài | M7-10.1 proposal Accept/Reject | Có đề xuất | Câu hỏi có nút trong chat | P3 |
| Không có cổng xác nhận cho lệnh phá hủy | autonomy "Propose" (M5-14.4.3) | **Ferro hơn** | — | — |
| Khóa API chỉ giữ trong bộ nhớ, giao cho trình quản lý mật khẩu | M7-10.5 | Ferro là app desktop | Dùng keychain của hệ điều hành (nếu chưa) | P3 |

### 1.5 Ribbon và thanh ngữ cảnh lệnh (`ui/ribbon`)

| Tính năng Chili3D | Leaf / phòng Ferro | Ferro có / thiếu | Ý tưởng nên học | Ưu tiên |
|---|---|---|---|---|
| Split button lấy lệnh **dùng gần nhất** làm nút chính | M7-17.14 | Thiếu, chờ chủ dự án | Bằng chứng thêm cho M7-17.14 | P2 |
| Tab ngữ cảnh: mở thì nhớ tab trước, đóng thì quay lại | M7-1.2 *Modify \| <Category>* | **Có** | — | — |
| **Thanh ngữ cảnh lệnh**: khi lệnh chạy, hiện biểu tượng, tên và tham số của lệnh; điều khiển chọn tự động theo kiểu (vật liệu, combobox, ô biểu thức có đơn vị, checkbox); tham số ẩn/hiện theo tham số khác; ô biểu thức **lưu chuỗi**, không lưu số | M6-13 (panel sinh từ schema lệnh) | Thiếu | Mẫu tốt cho M6-13: sinh từ schema MCP, điều khiển theo kiểu tham số, phụ thuộc hiển thị | P2 |
| Tooltip nút ghi phím tắt đang dùng và cập nhật khi đổi hồ sơ | M5-11, registry | Cần kiểm | — | P3 |
| Phím tắt chuỗi hai phím kiểu Revit (M rồi V) | M5-11 keymap Revit | Có | — | — |

### 1.6 Trao đổi dữ liệu (`dataExchange`, `wasm/converter`)

| Tính năng Chili3D | Leaf / phòng Ferro | Ferro có / thiếu | Ý tưởng nên học | Ưu tiên |
|---|---|---|---|---|
| Nhập STEP/IGES/BREP/STL; xuất STEP/IGES/BREP/STL/PLY/OBJ | interop; ADR 0007 (solidcore có STEP) | Ferro có IFC/OBJ/glTF; **chưa có STEP** | Khi solidcore vào (M5-16): nhập STEP thành Form (cây nhóm chỉ tạo khi nút có hơn một con; mỗi màu nhập vào thành một vật liệu); xuất STEP cho Form/phần tử | P2 (đề xuất 5.5) |
| Xuất STL không cần giao diện, cùng một đường mã cho app và server MCP | `ferro-cli`, `ferro-io` | Có OBJ/glTF headless | Thêm STL nhị phân (in 3D, mô hình kiến trúc) rẻ, không cần kernel | P3 |
| Bỏ hình học tham chiếu (mặt phẳng chuẩn) khi xuất; áp biến đổi thế giới | interop | Cần kiểm | Bỏ `ReferencePlane`/`Level` khỏi xuất lưới | P3 |

## 2. Phát hiện quan trọng nhất

1. **Object tracking** là lỗ hổng lớn nhất so với SketchUp mà Chili3D cũng có. Ferro đã ghi "Missing: hover tracking" nhưng chưa có leaf riêng.
2. **Cách giữ tham chiếu khi dựng lại** của Chili3D chín hơn Ferro ở tầng dự phòng: id lịch sử → dấu vân tay hình học → "mơ hồ thì báo, không đoán" → ghi lại tham chiếu sau mỗi lần thành công. Ferro có D-25 (id + lineage) và M5-19 (không tự gắn lại); thiếu đúng phần ở giữa. Phần này nên đặt cùng M5-16/M5-17 trước khi có kernel mặt cong và fillet.
3. **Hoàn tác theo lượt chat** cùng **nhật ký nén ngữ cảnh** đáng làm ngay cho AI panel, nhất là với mô hình cục bộ cửa sổ nhỏ.
4. Ở chỗ chọn đối tượng (window/crossing, màu hover khác màu chọn), View Cube, khóa trục bằng phím và cổng xác nhận của agent, **Ferro đã hơn**. Không học.

## 3. Ghi nhận phụ

- Chili3D có chương trình JSON `run_program` cho agent, giống ý `run_python` của Ferro nhưng hẹp hơn. Hướng Python SDK của Ferro (ADR 0005) linh hoạt hơn.
- Plugin của Chili3D không có sandbox. Domain lạ thì hỏi "Tin / Không tin", tin thì lưu vĩnh viễn. Ferro (ADR 0009) nên giữ quyền theo người dùng và chạy qua `run_python` host như hiện tại.
- Plugin "visual programming" kiểu Grasshopper (Rete.js) chỉ là mẫu ý tưởng cho tương lai, chưa có leaf.

## 4. Không áp dụng

| Tính năng | Lý do |
|---|---|
| OpenCascade WASM và mọi thứ xây trên lịch sử OCCT (BRepAlgoAPI history, mesher OCCT) | Ferro dùng solidcore qua `ferro-kernel` (ADR 0007, D-78) |
| Bộ giải "garlic" và 62 loại ràng buộc tiếp tuyến/độ cong giữa conic, bezier, NURBS | AGPL. D-54 chỉ cần bộ giải trong sketch profile và family editor; phạm vi Ferro nhỏ hơn nhiều |
| Cây feature, thanh rollback, dựng lại toàn bộ từ danh sách feature, cache theo từng feature | Ferro là mô hình hóa trực tiếp (Form) cộng phần tử BIM tham số; regeneration theo phụ thuộc (D-54), không theo timeline |
| Body pattern lặp cả chuỗi feature; feature "transform" thay cho việc đổi vị trí | Cùng lý do; Ferro có Array và Move là `Command` |
| Cầu nối qua URL `?bridge=`, xử lý lỗi mixed-content, Credential Management API, tải file qua trình duyệt | Chỉ có trên web; Ferro là app desktop có Ferro Link |
| Plugin tải từ URL/zip qua ES module, import map | Chỉ có trên web; Ferro dùng thư mục plugin + manifest + Python (ADR 0009) |
| Cảm ứng nhiều ngón trên trình duyệt | Chỉ có trên web; trackpad desktop tính riêng (P3 ở 1.2) |
| Gizmo trục 2D bằng canvas | View Cube của Ferro đã đầy đủ hơn |
| Hồ sơ chuột Blender, Creo | Ngoài đối tượng người dùng (kiến trúc sư: Revit, SketchUp) |

## 5. Đề xuất leaf mới và quyết định

Quyết định của giám đốc, 2026-11-28:

| Đề xuất | Quyết định | Ghi chú |
|---|---|---|
| M6-14 Object tracking | **Duyệt** | Đã thêm vào TREE (drawing-tools, verify: qa-release) |
| M7-10.15 Hoàn tác theo lượt chat, nhật ký ngữ cảnh | **Duyệt** | Đã thêm vào TREE (ai-agents, verify: qa-release, app-ui) |
| M5-29 Khớp tham chiếu khi dựng lại | **Soạn ADR trước** | [ADR 0027](../decisions/0027-reference-matching-on-regeneration.md) (Proposed, D-96). Chỉ thêm leaf khi ADR được duyệt |
| M7-7.3.17 Chẩn đoán ràng buộc trong family editor | **Để sau** | Chờ family editor (M7-7.3.14, M7-7.3.15) có hình hài, và chờ ADR 0026 (bộ giải ràng buộc) qua spike rồi được duyệt. Chưa có gì để chẩn đoán |
| M5-30 STEP qua solidcore | **Để sau** | Chờ kernel mặt cong (M5-9, M5-16) đủ chín. Nhu cầu STEP của người dùng kiến trúc chưa gấp bằng IFC/Revit. Riêng ý xuất STL nhị phân có thể đề xuất lại như một việc nhỏ của interop |

Mô tả gốc của các đề xuất (giữ để tra cứu):

1. **M6-14 Object tracking (drawing-tools, `ferro-snap`)**: dừng chuột trên một điểm snap để nhặt nó (tối đa khoảng 4 điểm, bỏ điểm cũ nhất; dừng lại lần nữa thì bỏ). Từ điểm đã nhặt phát tia theo trục và theo hướng song song/vuông góc đã suy. Snap cho ra giao tia–tia, tia–cạnh, tia–mặt. Đường nét đứt có màu trục, nhãn khoảng cách. Thêm vào thứ tự D-60 giữa edges và directions; cập nhật D-60 và `docs/tools/README.md`. Gồm cả gợi ý "suýt trúng" và giữ tâm cung đã lộ.
   - accept gợi ý: `cargo test -p ferro-snap tracking` (nhặt / bỏ, giao hai tia, tia–cạnh, góc nhìn suy biến, 5 km); qa/ui script chứng minh trên màn hình. Verify: qa-release.
2. **M5-29 Khớp tham chiếu khi dựng lại (kernel + bim-model; cần ADR)**: khi lineage không đủ, dùng tầng dự phòng dấu vân tay hình học (tâm, diện tích, pháp tuyến, có cổng pháp tuyến cho mặt phẳng). Chỉ nhận khi có một ứng viên rõ ràng, hòa thì `Failure` "ambiguous" đưa vào M5-19. Cạnh biên mang tên nguyên tử của cặp mặt; chọn trên mảnh tách thì không lan. Re-anchor sau mỗi lần dựng lại thành công. Thêm các case "id vàng" vào corpus M5-17. Cần ADR vì đổi luật D-25 và thêm mã lỗi ổn định.
3. **M7-10.15 Hoàn tác theo lượt và nhật ký ngữ cảnh (ai-agents, app-ui reviewer)**: mỗi tin nhắn người dùng ghi điểm stack undo; nút "Hoàn tác lượt này" undo mọi thay đổi có actor là AI kể từ đó (từ chối nếu người dùng đã sửa xen giữa, và nói rõ). Lượt cũ bị cắt được gấp vào nhật ký có giới hạn, phân loại theo công cụ (dựng / trạng thái / đọc); dựng lại nhật ký khi mở lại chat. Thêm luật "tool mới chỉ thêm vào cuối" vào team doc ai-agents.
4. **M7-7.3.17 Chẩn đoán ràng buộc trong family editor (families + core-geometry; theo D-54)**: thanh trạng thái hiện DOF / "Đủ ràng buộc" / "Xung đột"; tô màu phần còn tự do; kích thước thừa tự thành kích thước tham khảo; nút "Tìm thủ phạm" có ngân sách thử và báo "xóa MỘT trong …". Chặn bởi M7-7.3.14/15; lựa chọn bộ giải là một ADR riêng (không dùng mã AGPL).
5. **M5-30 STEP qua solidcore (interop; chặn bởi M5-16 mặt cong)**: `import_step` tạo Form (nhóm chỉ khi nút có hơn một con, mỗi màu thành một `Material`), `export_step` cho Form và thân phần tử; kèm STL nhị phân headless (không cần kernel, làm trước được). Tên lệnh MCP phải qua glossary; định dạng mới cần ADR theo §7.3.

## Nguồn

- Chili3D, AGPL-3.0: <https://github.com/xiangechen/chili3d>, các gói `core/src/{snap,step,selection*}`, `three/src`, `parametric/`, `ai/`, `ui/src/ribbon`, `builder/src/defaultDataExchange.ts`, `wasm/src/converter.ts`; sách hướng dẫn `docs/manual/06-parametric-modeling.md`, `07-sketch.md`.
- Ferro: `docs/tasks/TREE.md`, `docs/foundation/README.md` (D-25, D-54, D-60, D-72), `docs/tools/README.md`, `docs/tools/select.md`, `docs/tools/curve-edit.md`, ADR 0007, 0010, 0012, 0022.
