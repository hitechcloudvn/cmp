<p align="center"><img src="docs/presentation/images/banner-en.png" alt="HiTechCloud CMP: Sell, bill and run infrastructure services from one place: VMs, hosting, domains, Kubernetes and AI"></p>

# HiTechCloud CMP

**English** · [Tiếng Việt](README.vi.md)

HiTechCloud CMP is the storefront, billing system and control panel for a hosting or cloud provider. Customers order and manage virtual machines, physical servers, hosting, domains, Kubernetes, storage, networks, licences and AI models. Staff handle prices, invoices, tickets and nodes. The server is written in Rust, the two web apps are separate, and every function has a REST API.

**Showcase**: [features, flow, components](docs/presentation/SHOWCASE.md) · **Overview deck**: [PowerPoint](docs/presentation/cmp-en.pptx), [PDF](docs/presentation/cmp-en.pdf)

<p align="center"><img src="docs/presentation/images/features-en.png" alt="What it covers: 35 provisioning modules; 81 payment gateways; Domains and DNS; Billing; AI model sales; Apps"></p>

<p align="center">
<img src="docs/presentation/images/shot-portal-store.png" width="32%" alt="Customer portal: the store, sample catalogue">
<img src="docs/presentation/images/shot-portal-service.png" width="32%" alt="A sample virtual machine seen by its owner">
<img src="docs/presentation/images/shot-admin-home.png" width="32%" alt="Admin overview with sample data">
<img src="docs/presentation/images/shot-admin-services.png" width="32%" alt="Services running for sample customers">
<img src="docs/presentation/images/shot-admin-modules.png" width="32%" alt="Module catalogue, each marked with its status">
</p>

## How it works

<p align="center"><img src="docs/presentation/images/flow-en.png" alt="Customer orders → Payment is confirmed → Worker provisions → Customer manages → Renewal runs"></p>

## Components

| Part | Folder |
|---|---|
| API, background jobs, billing | `crates/server` |
| Infrastructure modules, payment gateways, registrars | `crates/modules`, `connectors` |
| Agent on the nodes (KVM, Virtuozzo, Incus, WireGuard, proxy) | `crates/agent` |
| `hcmp` command line | `crates/cli` |
| Customer portal and admin site | `frontend` |
| Windows, macOS, Linux, Android and iOS apps | `apps/tauri` |
| HarmonyOS app | `apps/harmony` |
| API clients for TypeScript, Python and PHP | `sdk` |
| Installer | `deploy` |

## Install

Download a release, unpack it and run it on Ubuntu 24.04 or Debian 13. Point both domain names at the server first.

```bash
sudo ./cmpctl install --portal my.example.com --admin admin.example.com --email admin@example.com
```

Docker, updates, backups and adding nodes are covered in [docs/install.md](docs/install.md).

## Development

You need Rust, Node 22 and PostgreSQL 16.

```bash
export DATABASE_URL=postgres://cmp:cmp@localhost/cmp CMP_MASTER_KEY=$(openssl rand -hex 32)
```

```bash
cargo run -p htc-server -- seed --demo
```

```bash
cargo run -p htc-server -- serve
```

```bash
cd frontend && npm ci && npm run dev:portal
```

Tests: `cargo test --workspace` and `cd frontend && npm test && npm run check`.

## Test status

Modules, payment gateways, registrars and AI providers were written from public documentation and tested against mock servers. None has run with a real account yet. The module catalogue in the admin site says so for each one. Test every module you plan to sell before you open it to customers.

## Documentation

These documents are in Vietnamese.

- [Installation and operation](docs/install.md)
- [REST API](docs/api.md)
- [Selling AI models](docs/ai.md)
- [Apps](docs/apps.md)
- [Moving from HostBill or WHMCS](docs/migration.md)
- [Writing a module in JSON](docs/connector-sdk.md)
- [Writing a payment gateway in JSON](docs/gateway-sdk.md)
- [What is done and what is missing](docs/coverage.md)

## Licence

The API clients in `sdk/` use the [MIT licence](sdk/LICENSE): anyone may use them, including commercially. Everything else is under [PolyForm Noncommercial 1.0.0](LICENSE), which is not an open-source licence:

- **Allowed:** reading, running, changing and sharing for noncommercial purposes such as study, research and personal use. Schools, charities and public bodies may use it too.
- **Not allowed:** using it in a business, selling or reselling it, or offering it as a paid service.

For commercial use, contact HiTechCloud for a separate licence. This summary is only for convenience; the text in `LICENSE` is what applies.

Third-party libraries keep their own licences.

## Project documents

[License](LICENSE) · [Notices](NOTICE) · [Security policy](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Support](SUPPORT.md) · [Changelog](CHANGELOG.md)
