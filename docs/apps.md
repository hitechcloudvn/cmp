# Ứng dụng

Một ứng dụng dùng cho cả khách và quản trị. Lần đầu mở, nhập địa chỉ hệ thống hoặc quét mã QR ở **Tài khoản, Bảo mật**. Lưu được nhiều hệ thống. Giao diện nằm sẵn trong máy; trang bên ngoài và trang thanh toán mở bằng trình duyệt.

| Nền tảng | Dựng ở đâu | Cần gì để phát hành |
|---|---|---|
| Linux (deb, rpm, AppImage) | Linux | Không |
| Windows (exe, msi) | Windows | Chứng chỉ ký mã, nếu không Windows sẽ cảnh báo |
| macOS (dmg) | macOS | Apple Developer để ký và công chứng |
| Android (apk, aab) | Linux, macOS, Windows | Khoá ký; tài khoản Google Play, AppGallery |
| iOS | macOS có Xcode | Apple Developer; không có thì không cài lên iPhone được |
| HarmonyOS (hap) | DevEco Studio | Tài khoản Huawei Developer |

Bản macOS trong trang phát hành chỉ có chữ ký tạm, chưa công chứng. Nếu macOS không cho mở, vào **Cài đặt hệ thống, Quyền riêng tư và bảo mật** rồi bấm **Vẫn mở**.

## Dựng

```bash
cd frontend && npm ci && cd ../apps/tauri && npm ci && npm run build
```

Gắn sẵn địa chỉ để khách mở app là vào thẳng: đặt `HCMP_SERVER=https://my.example.com` trước khi dựng.

Android: đặt `ANDROID_HOME`, `NDK_HOME` rồi chạy `npm run ui && npx tauri android build --apk`. Khoá ký thật khai trong `src-tauri/gen/android/keystore.properties`:

```
storeFile=/duong/dan/release.jks
password=...
keyAlias=...
```

Thiếu tệp này thì APK ký bằng khoá thử: cài được để dùng thử, không đưa lên chợ được và phải gỡ ra khi chuyển sang bản ký thật.

iOS: trên máy Mac chạy `npm run ui && npx tauri ios init && npx tauri ios build`.

HarmonyOS: chạy `npm run ui` trong `apps/tauri`, mở `apps/harmony` bằng DevEco Studio, tạo chữ ký ở **File, Project Structure, Signing Configs** rồi **Build Hap**.

## Chưa có

Thông báo đẩy khi ứng dụng đã đóng (cần tài khoản FCM, APNs, Huawei Push). Hiện ứng dụng hỏi thông báo mới mỗi phút khi đang mở.
