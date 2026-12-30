# Chuyển từ HostBill hoặc WHMCS

Trang **Hệ thống, Nhập và xuất** nhận một tệp JSON gồm khách, dịch vụ và tên miền, giữ nguyên tên cột của hệ thống cũ. Chạy thử trước, xem báo cáo, rồi nhập thật. Chạy lại không tạo trùng.

Mật khẩu khách không chuyển sang; khách đặt lại bằng **Quên mật khẩu**. Hoá đơn cũ không được nhập; giữ hệ thống cũ ở chế độ chỉ xem để tra cứu. Mật khẩu dịch vụ cũng không chuyển sang.

## Trích dữ liệu

Chạy trên bản sao lưu của cơ sở dữ liệu cũ, bằng tài khoản chỉ đọc. Lệnh dưới dành cho WHMCS, MySQL 5.7 trở lên:

```sql
SELECT JSON_OBJECT(
 'clients', (SELECT JSON_ARRAYAGG(JSON_OBJECT('id',id,'email',email,'firstname',firstname,'lastname',lastname,'companyname',companyname,'phonenumber',phonenumber,'address1',address1,'city',city,'state',state,'postcode',postcode,'country',country,'tax_id',tax_id,'credit',credit,'status',status,'datecreated',datecreated)) FROM tblclients),
 'services', (SELECT JSON_ARRAYAGG(JSON_OBJECT('id',id,'userid',userid,'packageid',packageid,'domain',domain,'username',username,'dedicatedip',dedicatedip,'domainstatus',domainstatus,'billingcycle',billingcycle,'amount',amount,'nextduedate',nextduedate,'regdate',regdate)) FROM tblhosting),
 'domains', (SELECT JSON_ARRAYAGG(JSON_OBJECT('id',id,'userid',userid,'domain',domain,'status',status,'registrationdate',registrationdate,'expirydate',expirydate,'recurringamount',recurringamount)) FROM tbldomains));
```

HostBill lưu cùng loại dữ liệu trong các bảng `hb_client_details`, `hb_client_access`, `hb_accounts`, `hb_domains`; tên cột khác nhau giữa các phiên bản. Trích ra JSON có ba mảng `clients`, `services`, `domains` với một trong các tên cột sau:

| Dữ liệu | Tên cột được nhận |
|---|---|
| Mã khách | `id`, `client_id` |
| Tên, công ty, liên hệ | `firstname`, `lastname`, `companyname`, `phonenumber`, `address1`, `city`, `state`, `postcode`, `country`, `tax_id` |
| Số dư | `credit` |
| Dịch vụ | `id`, `client_id`, `product_id`, `domain`, `username`, `ip`, `status`, `billingcycle`, `total`, `next_due`, `date_created`, `server_name`, `vmid` |
| Tên miền | `id`, `client_id`, `name`, `status`, `expires`, `date_created`, `recurring_amount` |

## Nối sản phẩm

Khai mã sản phẩm cũ ứng với **đường dẫn** của sản phẩm mới, ví dụ `{"12": "cloud-server-2027-s"}`. Dịch vụ của sản phẩm chưa nối bị bỏ qua và được liệt kê trong báo cáo.

## Thứ tự nên làm

1. Tạo sản phẩm, giá, máy chủ trong CMP và kiểm tra kết nối.
2. Chạy thử, sửa các dòng bị báo.
3. Tắt tự động hoá của hệ thống cũ (xuất hoá đơn, tạm ngưng), trích lại lần cuối và nhập thật.
4. Mở **Máy chủ**, mục **Máy và tài khoản đang có** để đối chiếu.
5. Bật tự động hoá trong CMP.
