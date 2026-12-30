<?php
// SPDX-License-Identifier: MIT
// Copyright (c) 2026 HiTechCloud
/** HiTechCloud CMP cho PHP 8.0+ (cần ext-curl). */
class HcmpError extends RuntimeException
{
    public function __construct(public string $errorCode, string $message, public int $status) { parent::__construct($message, $status); }
}

class Hcmp
{
    public function __construct(private string $url, private string $key, private int $timeout = 60, private int $retries = 3) { $this->url = rtrim($url, '/'); }
    public function get(string $path, array $query = []): mixed { return $this->request('GET', $path . ($query ? '?' . http_build_query($query) : '')); }
    /** $idempotencyKey: đặt theo mã giao dịch của bạn để chạy lại chương trình cũng không tạo trùng. */
    public function post(string $path, array $body = [], ?string $idempotencyKey = null): mixed { return $this->request('POST', $path, $body, $idempotencyKey ?? bin2hex(random_bytes(16))); }
    public function put(string $path, array $body = []): mixed { return $this->request('PUT', $path, $body); }
    public function delete(string $path): mixed { return $this->request('DELETE', $path); }

    /** Thử lại khi mất mạng, 429 và 502-504. POST luôn kèm khoá chống trùng nên thử lại an toàn. */
    public function request(string $method, string $path, ?array $body = null, ?string $idem = null): mixed
    {
        $h = ['Authorization: Bearer ' . $this->key, 'User-Agent: hcmp-php'];
        if ($body !== null) $h[] = 'Content-Type: application/json';
        if ($idem) $h[] = 'Idempotency-Key: ' . $idem;
        for ($n = 0; ; $n++) {
            $wait = 0;
            $c = curl_init($this->url . $path);
            curl_setopt_array($c, [CURLOPT_CUSTOMREQUEST => $method, CURLOPT_RETURNTRANSFER => true, CURLOPT_TIMEOUT => $this->timeout, CURLOPT_HTTPHEADER => $h,
                CURLOPT_HEADERFUNCTION => function ($c, $l) use (&$wait) { if (stripos($l, 'retry-after:') === 0) $wait = (int) substr($l, 12); return strlen($l); }]);
            if ($body !== null) curl_setopt($c, CURLOPT_POSTFIELDS, json_encode($body ?: new stdClass(), JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR));
            $r = curl_exec($c);
            $status = (int) curl_getinfo($c, CURLINFO_RESPONSE_CODE);
            $err = curl_error($c);
            if ($r !== false && $status >= 200 && $status < 300) return json_decode($r, true, 512, JSON_THROW_ON_ERROR);
            if ($n < $this->retries && ($r === false || in_array($status, [429, 502, 503, 504], true))) { usleep((int) (($wait > 0 ? min($wait, 60) : 0.5 * 2 ** $n) * 1e6)); continue; }
            if ($r === false) throw new HcmpError('network', $err, 0);
            $e = json_decode($r, true)['error'] ?? [];
            throw new HcmpError($e['code'] ?? 'http', $e['message'] ?? "HTTP $status", $status);
        }
    }

    /** Kiểm tra chữ ký webhook trên phần thân gốc: file_get_contents('php://input'). */
    public static function verifyWebhook(string $secret, string $timestamp, string $body, string $signature, int $tolerance = 300): bool
    {
        return ctype_digit($timestamp) && abs(time() - (int) $timestamp) <= $tolerance && hash_equals(hash_hmac('sha256', "$timestamp.$body", $secret), strtolower($signature));
    }
}
