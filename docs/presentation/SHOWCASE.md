<p align="center"><img src="images/banner-en.png" alt="HiTechCloud CMP"></p>

# HiTechCloud CMP: showcase

**English** · [Tiếng Việt](SHOWCASE.vi.md) · [Back to README](../../README.md)

Sell, bill and run infrastructure services from one place: VMs, hosting, domains, Kubernetes and AI.

Download: [PowerPoint](cmp-en.pptx) · [PDF](cmp-en.pdf)

## Why put it in one system

| Before | With this project |
| --- | --- |
| Billing, provisioning and support live in separate tools | One database holds orders, services, invoices and tickets |
| Adding a provider means writing and deploying code | New modules and payment gateways can be described in JSON files |
| Migrating from an old billing system is risky | There is an import path for HostBill and WHMCS, with a list of what is missing |

## What it covers

<img src="images/features-en.png" alt="35 provisioning modules; 81 payment gateways; Domains and DNS; Billing; AI model sales; Apps">

## Screenshots

**Customer portal: the store, sample catalogue**

<img src="../../docs/presentation/images/shot-portal-store.png" alt="Customer portal: the store, sample catalogue">

**A sample virtual machine seen by its owner**

<img src="../../docs/presentation/images/shot-portal-service.png" alt="A sample virtual machine seen by its owner">

**Admin overview with sample data**

<img src="../../docs/presentation/images/shot-admin-home.png" alt="Admin overview with sample data">

**Services running for sample customers**

<img src="../../docs/presentation/images/shot-admin-services.png" alt="Services running for sample customers">

**Module catalogue, each marked with its status**

<img src="../../docs/presentation/images/shot-admin-modules.png" alt="Module catalogue, each marked with its status">

## From order to running service

<img src="images/flow-en.png" alt="Customer orders → Payment is confirmed → Worker provisions → Customer manages → Renewal runs">

## How the code is organised

| Part | What it does |
| --- | --- |
| crates/server | API, background jobs and billing |
| crates/modules, connectors | Infrastructure modules, payment gateways and registrars |
| crates/agent | Agent for KVM, Virtuozzo, Incus, WireGuard and proxy nodes |
| crates/cli | The hcmp command line |
| frontend | Customer portal and admin site |
| apps | Tauri apps and the HarmonyOS app |
| sdk | API clients for TypeScript, Python and PHP, MIT licence |

## Install and try

1. Point two domain names at a fresh Ubuntu 24.04 or Debian 13 server
2. Unpack a release and run cmpctl install as shown
3. Finish the setup checklist on the admin home page
4. Connect one test server and try each action before selling it

```bash
# server: Ubuntu 24.04 or Debian 13
sudo ./cmpctl install --portal my.example.com \
  --admin admin.example.com --email admin@example.com

# development: Rust, Node 22, PostgreSQL 16
export DATABASE_URL=postgres://cmp:cmp@localhost/cmp
export CMP_MASTER_KEY=$(openssl rand -hex 32)
cargo run -p htc-server -- seed --demo
cargo run -p htc-server -- serve
cd frontend && npm ci && npm run dev:portal
```

## What to check first

- **Modules not run on real accounts.** They were written from public documentation and tested against mock servers only.
- **Not a full HostBill replacement.** Compare your active HostBill modules with docs/coverage.md before you migrate.
- **HarmonyOS app not built.** Only the source exists. It has not been compiled or run on a device.
- **Server errors are in Vietnamese.** The interface has Vietnamese and English; messages returned by the server are Vietnamese only.

## Deck preview

[<img src="images/deck-en.png" alt="Deck preview">](cmp-en.pdf)
