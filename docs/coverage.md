# Đã có gì, còn thiếu gì

**Quan trọng:** module, cổng thanh toán, nhà đăng ký và nhà cung cấp AI được viết theo tài liệu công khai và kiểm thử với máy chủ giả lập. Chưa cái nào chạy với tài khoản thật. Trang **Danh mục module** ghi rõ điều này; hãy thử từng cái trước khi mở bán.

## Module

| Loại | Module |
|---|---|
| Hosting | cPanel/WHM, DirectAdmin, Plesk, CyberPanel, Enhance, HestiaCP |
| Máy ảo | KVM (agent), Proxmox VE, Virtuozzo Hybrid Infrastructure, Virtuozzo Hybrid Server/OpenVZ, VMware vCenter/ESXi, Hyper-V, XCP-ng/XenServer, OpenStack, CloudStack, Incus/LXC, SolusVM 1, Virtualizor |
| Bán lại cloud | Hetzner, DigitalOcean, Vultr, Linode |
| Máy vật lý | Redfish (iDRAC, iLO, Supermicro) |
| Nền tảng | Kubernetes, Virtuozzo PaaS, Ceph S3, Pterodactyl |
| Mạng, DNS | WireGuard, Proxy, PowerDNS, Cloudflare |
| Khác | Gói token AI, Softaculous, webhook có chữ ký, bàn giao thủ công |
| Nhà đăng ký | HiTechCloud Registrar, EPP, ResellerClub, Namecheap, GoDaddy, thủ công |

Module HostBill không có trong bảng này thì nối được bằng JSON ([connector-sdk.md](connector-sdk.md)) hoặc webhook, nhưng chưa có sẵn.

## Cổng thanh toán

81 cổng có sẵn. HostBill liệt kê 106 cổng; các cổng dưới đây chưa có:

- **Bắt nhập số thẻ ngay trên trang của bạn, kéo theo chuẩn PCI DSS**: USA ePay, E-xact, Quantum, NaviGate, Planet Authorize, IP Pay, BluePay, Moneris, PSiGate, RocketGate, PayJunction, Payeezy, BillPro, Collective POS, QuickBooks Payments, Braintree, Culqi.
- **Cần hợp đồng, chứng thư riêng hoặc thiếu tài liệu công khai**: PagoMaster, Payson, TrustPay, Elavon, KNET, Swish, GoAllPay, PostFinance.
- **Đã ngừng**: Coinbase Commerce, WePay, PayPal Billing Agreements.

iDEAL, Bancontact, SEPA và ghi nợ ngân hàng đi qua Mollie, MultiSafepay, Buckaroo hoặc GoCardless.

## So với NexCMP

Đã có phần lõi: tự khởi tạo, theo giờ và theo tháng, VPC, Auto Scaling, HA, snapshot, sao lưu, tường lửa, màn hình từ xa, máy vật lý, IPAM, tủ rack, đại lý, trợ lý AI, MCP, cấu hình dạng YAML.

Chưa có:
- Cài hệ điều hành từ ISO do khách tải lên; tiến độ tải mẫu hệ điều hành.
- Duyệt đổi gói và đặt cọc riêng cho máy vật lý.
- Lưu thẻ để tự trừ.
- Agent riêng cho node Proxmox (dùng API của Proxmox).
- 16 ngôn ngữ; hiện có tiếng Việt và tiếng Anh. Câu báo lỗi từ máy chủ mới có tiếng Việt.

## So với HostBill

Chưa đối chiếu từng module trong chợ HostBill, nên không coi đây là bản thay thế đầy đủ. Trước khi chuyển, hãy liệt kê các module HostBill bạn đang bật và so với bảng trên. Cửa hàng chưa có trình kéo thả giao diện.

## Ứng dụng

Xem [apps.md](apps.md). Bản HarmonyOS mới có mã nguồn, chưa dựng và chưa chạy trên máy thật. Thông báo đẩy khi đóng ứng dụng chưa có.
