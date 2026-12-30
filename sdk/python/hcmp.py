# SPDX-License-Identifier: MIT
# Copyright (c) 2026 HiTechCloud
"""HiTechCloud CMP cho Python 3.9+. Chỉ dùng thư viện chuẩn."""
import hashlib
import hmac
import json
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid


class HcmpError(Exception):
    def __init__(self, code, message, status):
        super().__init__(message)
        self.code, self.status = code, status


class Hcmp:
    def __init__(self, url, key, timeout=60, retries=3):
        self.url, self.key, self.timeout, self.retries = url.rstrip("/"), key, timeout, retries

    def get(self, path, **query):
        q = urllib.parse.urlencode({k: v for k, v in query.items() if v is not None})
        return self.request("GET", path + ("?" + q if q else ""))

    def post(self, path, body=None, idempotency_key=None):
        """idempotency_key: đặt theo mã giao dịch của bạn để chạy lại chương trình cũng không tạo trùng."""
        return self.request("POST", path, body or {}, idempotency_key or str(uuid.uuid4()))

    def put(self, path, body=None):
        return self.request("PUT", path, body or {})

    def delete(self, path):
        return self.request("DELETE", path)

    def request(self, method, path, body=None, idem=None):
        """Thử lại khi mất mạng, 429 và 502-504. POST luôn kèm khoá chống trùng nên thử lại an toàn."""
        h = {"Authorization": "Bearer " + self.key, "User-Agent": "hcmp-python"}
        data = None
        if body is not None:
            data, h["Content-Type"] = json.dumps(body).encode(), "application/json"
        if idem:
            h["Idempotency-Key"] = idem
        for n in range(self.retries + 1):
            wait = 0.5 * 2**n
            try:
                with urllib.request.urlopen(urllib.request.Request(self.url + path, data, h, method=method), timeout=self.timeout) as r:
                    return json.load(r)
            except urllib.error.HTTPError as e:
                if n < self.retries and e.code in (429, 502, 503, 504):
                    ra = e.headers.get("retry-after", "")
                    wait = min(int(ra), 60) if ra.isdigit() else wait
                else:
                    try:
                        x = json.load(e)["error"]
                    except Exception:
                        x = {}
                    raise HcmpError(x.get("code", "http"), x.get("message", f"HTTP {e.code}"), e.code) from None
            except (urllib.error.URLError, TimeoutError, ConnectionError) as e:
                if n == self.retries:
                    raise HcmpError("network", str(e), 0) from e
            time.sleep(wait)


def verify_webhook(secret, timestamp, body, signature, tolerance=300):
    """Kiểm tra chữ ký webhook trên phần thân gốc (bytes), chưa phân tích."""
    if not str(timestamp).isdigit() or abs(time.time() - int(timestamp)) > tolerance:
        return False
    body = body.encode() if isinstance(body, str) else body
    want = hmac.new(secret.encode(), str(timestamp).encode() + b"." + body, hashlib.sha256).hexdigest()
    return hmac.compare_digest(want.encode(), str(signature).lower().encode())
