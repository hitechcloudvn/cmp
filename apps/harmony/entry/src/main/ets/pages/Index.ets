// Vỏ HarmonyOS: phục vụ giao diện có sẵn trong rawfile/ui qua một tên miền ảo.
// Trang bên ngoài luôn mở ở trình duyệt của máy, không vào được khung này.
import { webview } from '@kit.ArkWeb';
import { common, Want } from '@kit.AbilityKit';
import { buffer } from '@kit.ArkTS';
import { fileIo, picker } from '@kit.CoreFileKit';
import { userAuth } from '@kit.UserAuthenticationKit';
import { cryptoFramework } from '@kit.CryptoArchitectureKit';
import { scanBarcode, scanCore } from '@kit.ScanKit';
import { notificationManager } from '@kit.NotificationKit';

// Trùng nguồn gốc mà máy chủ cho phép với ứng dụng cài trên máy (APP_ORIGINS).
const HOST: string = 'https://tauri.localhost/';
const AUTH: userAuth.UserAuthType[] = [userAuth.UserAuthType.FACE, userAuth.UserAuthType.FINGERPRINT, userAuth.UserAuthType.PIN];

function mime(name: string): string {
  if (name.endsWith('.html')) { return 'text/html'; }
  if (name.endsWith('.js')) { return 'text/javascript'; }
  if (name.endsWith('.css')) { return 'text/css'; }
  if (name.endsWith('.svg')) { return 'image/svg+xml'; }
  if (name.endsWith('.png')) { return 'image/png'; }
  if (name.endsWith('.woff2')) { return 'font/woff2'; }
  if (name.endsWith('.json')) { return 'application/json'; }
  return 'application/octet-stream';
}

class Native {
  private ctx: common.UIAbilityContext;
  private note: number = 1;

  constructor(ctx: common.UIAbilityContext) {
    this.ctx = ctx;
  }

  open(uri: string): void {
    if (!/^(https?|mailto|tel):/i.test(uri)) { return; }
    const want: Want = { action: 'ohos.want.action.viewData', entities: ['entity.system.browsable'], uri: uri };
    this.ctx.startAbility(want).catch((e: Error) => console.error(`Không mở được liên kết: ${e.message}`));
  }

  async save(name: string, data: string): Promise<boolean> {
    const o = new picker.DocumentSaveOptions();
    o.newFileNames = [name];
    const uris: string[] = await new picker.DocumentViewPicker(this.ctx).save(o);
    if (uris.length === 0) { return false; }
    const f = await fileIo.open(uris[0], fileIo.OpenMode.WRITE_ONLY | fileIo.OpenMode.TRUNC);
    try {
      await fileIo.write(f.fd, buffer.from(data, 'base64').buffer);
    } finally {
      await fileIo.close(f);
    }
    return true;
  }

  async notify(title: string, body: string): Promise<void> {
    if (!(await notificationManager.isNotificationEnabled())) { await notificationManager.requestEnableNotification(this.ctx); }
    await notificationManager.publish({
      id: this.note++,
      content: { notificationContentType: notificationManager.ContentType.NOTIFICATION_CONTENT_BASIC_TEXT, normal: { title: title, text: body } }
    });
  }

  async scan(): Promise<string> {
    const r: scanBarcode.ScanResult = await scanBarcode.startScanForResult(this.ctx, { scanTypes: [scanCore.ScanType.QR_CODE], enableMultiMode: false, enableAlbum: true });
    return r.originalValue;
  }

  bioReady(): boolean {
    return AUTH.some((t: userAuth.UserAuthType): boolean => {
      try {
        userAuth.getAvailableStatus(t, userAuth.AuthTrustLevel.ATL1);
        return true;
      } catch (e) {
        return false;
      }
    });
  }

  bio(title: string): Promise<boolean> {
    return new Promise<boolean>((resolve) => {
      try {
        const challenge = cryptoFramework.createRandom().generateRandomSync(16).data;
        const u = userAuth.getUserAuthInstance({ challenge: challenge, authType: AUTH, authTrustLevel: userAuth.AuthTrustLevel.ATL1 }, { title: title });
        u.on('result', {
          onResult: (r: userAuth.UserAuthResult) => {
            u.off('result');
            resolve(r.result === userAuth.UserAuthResultCode.SUCCESS);
          }
        });
        u.start();
      } catch (e) {
        resolve(false);
      }
    });
  }
}

@Entry
@Component
struct Index {
  private web: webview.WebviewController = new webview.WebviewController();
  private native: Native = new Native(this.getUIContext().getHostContext() as common.UIAbilityContext);

  onBackPress(): boolean {
    if (this.web.accessBackward()) {
      this.web.backward();
      return true;
    }
    return false;
  }

  build() {
    Column() {
      Web({ src: HOST + 'index.html', controller: this.web })
        .javaScriptAccess(true)
        .domStorageAccess(true)
        .fileAccess(false)
        .mixedMode(MixedMode.None)
        .javaScriptProxy({ object: this.native, name: 'hcmpNative', methodList: ['open', 'save', 'notify', 'scan', 'bioReady', 'bio'], controller: this.web })
        .onLoadIntercept((e) => {
          const url: string = e.data.getRequestUrl();
          if (url.startsWith(HOST) || url.startsWith('blob:') || url === 'about:blank') { return false; }
          this.native.open(url);
          return true;
        })
        .onInterceptRequest((e) => {
          const url: string = e.request.getRequestUrl();
          if (!url.startsWith(HOST)) { return null; }
          const name: string = url.substring(HOST.length).split('?')[0].split('#')[0];
          const r = new WebResourceResponse();
          r.setResponseData($rawfile('ui/' + (name || 'index.html')));
          r.setResponseEncoding('utf-8');
          r.setResponseMimeType(mime(name || 'index.html'));
          r.setResponseCode(200);
          r.setReasonMessage('OK');
          r.setResponseIsReady(true);
          return r;
        })
        .width('100%')
        .height('100%')
    }
  }
}
