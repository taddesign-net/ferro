# Contributing to Ferro

Thanks for helping! Architects, developers, and architect-developers are all welcome.

**Read [docs/foundation/](docs/foundation/README.md) first.** It fixes the units,
coordinate systems, data model, naming and the way the model changes. AI agents:
see [AGENTS.md](AGENTS.md).

## Học viên BIM bắt đầu ở đây

Bạn là kiến trúc sư / kỹ sư BIM và chưa từng lập trình? Không sao. Làm theo 5 bước:

1. **Cài công cụ**
   - [GitHub Desktop](https://desktop.github.com/): đăng nhập bằng tài khoản GitHub của bạn.
   - [Claude Code](https://claude.com/claude-code): trợ lý AI đọc mã và làm việc cùng bạn. Mở nó trong thư mục dự án và hỏi bằng tiếng Việt.
2. **Chọn việc**: vào tab *Issues* của [taddesign-net/ferro](https://github.com/taddesign-net/ferro/issues),
   lọc nhãn `student` (hoặc `good first issue`). Comment "Mình nhận việc này" và chờ được giao.
3. **Fork và tạo nhánh**
   - Trên GitHub bấm **Fork** để có bản sao của riêng bạn.
   - Trong GitHub Desktop: *File → Clone repository* → chọn bản fork của bạn.
   - *Branch → New branch*, đặt tên theo việc, ví dụ `student/family-cua-di-2-canh`.
4. **Làm và kiểm tra**: sửa file (hoặc nhờ Claude Code sửa), xem kết quả trong Ferro, chụp
   màn hình. Trong GitHub Desktop viết mô tả ngắn và bấm **Commit**, rồi **Push origin**.
5. **Mở pull request (PR)**: GitHub Desktop → *Create Pull Request*. Điền mẫu PR và đính kèm ảnh.
   - **Ký CLA ở PR đầu tiên:** trong mục *CLA* của mẫu, thay `<your GitHub login>` bằng tên GitHub
     của bạn. Kiểm tra `CLA` sẽ xác nhận. Đọc [CLA](docs/legal/CLA.md) trước khi ký. Mẫu PR giữ sẵn
     dòng này cho các PR sau, bạn chỉ cần điền lại tên.
   - Một người review của team phụ trách sẽ duyệt. Sửa theo góp ý và push tiếp; PR tự cập nhật.
   - Bạn không tự merge. Maintainer merge khi CI xanh và đã được duyệt.

Cần giúp? Comment ngay trong issue hoặc PR, và gắn tên người hướng dẫn ghi trong issue.

## Ways to help

- **Designers / architects:** open an issue describing a workflow that hurts in Revit or SketchUp. Real pain points shape the roadmap.
- **Rust devs:** pick an issue labelled `good first issue`, or a box from [docs/ROADMAP.md](docs/ROADMAP.md).
- **Revit API devs:** the add-in in `revit-addin/` needs DirectShape import (milestone 3).
- **Docs / translation:** English and Vietnamese docs both welcome.

## Dev setup

```bash
rustup update stable
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

CI runs those same checks on Windows, macOS and Linux.

## Ground rules

1. **Geometry and model logic live in `ferro-core` only.** The app, the MCP server and the Revit add-in are thin layers on top.
2. **Every new tool is also an MCP tool.** If a human can do it, an agent should be able to as well.
3. **Units are millimetres internally.** Parse user input with `Length::parse`.
4. **Tests for kernel changes.** Geometry bugs are subtle, so add a test that would have caught yours.
5. Small PRs beat big PRs. Open an issue first for anything large.

## Comments in code

One-line `///` on public items, rare `//` for a non-obvious why, no task or history
narrative. Full rule: [AGENTS.md § Hard rules](AGENTS.md#hard-rules).

## Adding a command (and its MCP tool)

1. Add a struct implementing `Command` in `crates/ferro-core/src/ops/commands.rs`
   (`NAME` = `verb_noun`), register it in `any_command!`, and test it.
2. Describe it for AI readers in `ferro_tools::list()` (`crates/ferro-tools/src/lib.rs`)
   (the test `every_command_has_a_tool_with_the_same_name` enforces this).
3. If the app needs a tool for it, add a state in `crates/ferro-app/src/tools.rs`
   that previews and commits that command.

## License and CLA

Ferro is licensed under MPL-2.0. By contributing you agree your work is licensed under MPL-2.0 too.
Sign off every commit (`git commit -s`) to certify the [Developer Certificate of Origin](https://developercertificate.org/).

Outside contributions also need the [Contributor License Agreement](docs/legal/CLA.md)
(ADR 0010): add the CLA line to your first pull request's description; the `CLA`
check verifies it. An AI agent opening a pull request for you adds the line in your
name. The name "Ferro" and its logo follow [docs/legal/TRADEMARK.md](docs/legal/TRADEMARK.md).

Service code (accounts, licences, marketplace, payments) and every secret live in a
separate closed repository; this one holds only the open clients and the contract in
[docs/services/](docs/services/README.md). The lint refuses private keys and payment
secrets.
