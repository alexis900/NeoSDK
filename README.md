# NeoSDK

<p align="center">
  <img src="docs/assets/logo-wide.svg" alt="NeoSDK" width="640">
</p>

**Estado:** F3 completado (`0.3.0`): workspace Rust con `core`, `http`, `oidc`, `neoid`, `session`,
`neoserver` y fachada `neosdk`; fixtures de conformidad, ejemplos y CI. **NeoHub** es el piloto
migrado a `neosdk::neoid` + `neosdk::session`; el cliente opcional de NeoServer está validado por
dos consumidores potenciales (NeoHub H7 y NeoDNS). El spike del segundo consumidor de F2 sigue
pendiente. No hay paquetes publicados todavía.

NeoSDK es la base tecnológica compartida del ecosistema Neo para **integrar** aplicaciones y
servicios entre sí y con NeoID/NeoServer. Es una biblioteca de build-time, no un servicio, no un
proveedor de identidad y no un gateway.

Su objetivo es eliminar la duplicación accidental que ya existe entre NeoHub, NeoDNS, NeoStore y
futuras aplicaciones: flujos OIDC, clientes HTTP, errores, configuración, redacción de secretos y
contratos versionados. Cada aplicación sigue siendo autónoma: si NeoSDK no está presente o falla
en tiempo de build, la aplicación no depende de un runtime compartido; si NeoID o NeoServer caen,
solo se degradan las funciones que realmente los usan.

## Qué es y qué no es

| Es | No es |
|---|---|
| Librería cliente reutilizable y versionada | Un servidor, proxy o API gateway |
| Consumidor de contratos públicos de NeoID y NeoServer | Un segundo proveedor de identidad |
| Primitivas OIDC/OAuth 2.0, HTTP, errores, configuración y seguridad | Un almacén de usuarios, roles o sesiones de negocio |
| Conjunto modular con features opt-in | Un framework de aplicación ni una colección de utilidades genéricas |
| Contrato con tests de conformidad compartidos | Una interfaz de usuario (eso es NeoUI) |

## Documentación

| Documento | Contenido |
|---|---|
| [Propósito y alcance](docs/purpose.md) | Definición oficial, problemas, responsabilidades, límites y consumidores |
| [Revisión del ecosistema](docs/integrations/ecosystem.md) | Qué hacen hoy NeoHub, NeoDNS, NeoStore, NeoLists y NeoReader y qué conviene compartir |
| [Arquitectura](docs/architecture/overview.md) | Componentes, dependencias, flujos y diagramas |
| [Módulos y fronteras](docs/architecture/modules.md) | Responsabilidades, dependencias permitidas y criterios de extracción |
| [Contratos públicos](docs/architecture/public-api.md) | Interfaces preliminares y taxonomía de errores |
| [Repositorio](docs/architecture/repository.md) | Estructura, responsabilidad de cada directorio y herramientas |
| [Integración con NeoID](docs/integrations/neoid.md) | Contrato OIDC/OAuth 2.0, claims, sesión y carencias actuales |
| [Integración con NeoServer](docs/integrations/neoserver.md) | Cliente opcional, compatibilidad, conectividad y offline-first |
| [Modelo de amenazas](docs/security/threat-model.md) | Activos, actores, riesgos y mitigaciones |
| [Controles de seguridad](docs/security/controls.md) | Parámetros exigibles de TLS, OIDC, sesión, secretos y cadena de suministro |
| [Ejemplos de integración](docs/examples.md) | Uso previsto para backend confidencial, flujo nativo público y cliente NeoServer |
| [Desarrollo y CI/CD](docs/development.md) | Pruebas, versionado, distribución y puertas de calidad |
| [Roadmap](docs/roadmap.md) | Fases, entregables y condiciones de salida |
| [ADRs](docs/adr/) | Decisiones fundacionales |

## Relación con el ecosistema

```mermaid
flowchart TB
  subgraph Apps[Aplicaciones y servicios independientes]
    HUB[NeoHub]
    DNS[NeoDNS]
    STORE[NeoStore backend]
    LISTS[NeoLists backend + Android]
    READER[NeoReader]
    FUTURE[Futuras apps y servicios]
  end

  SDK[NeoSDK<br/>biblioteca de integración]
  ID[NeoID<br/>identidad y OAuth 2.0/OIDC]
  SERVER[NeoServer<br/>servicios, sincronización y eventos]
  UI[NeoUI<br/>interfaz]

  HUB --> SDK
  DNS --> SDK
  STORE --> SDK
  LISTS -.-> SDK
  FUTURE --> SDK
  HUB --> UI
  DNS --> UI
  STORE --> UI
  SDK -->|OIDC / OAuth 2.0 / JWKS / UserInfo| ID
  SDK -.->|cliente opcional y versionado| SERVER
  READER -.->|sin backend ni sync hoy| SERVER
```

Las flechas continúan dibujándose hacia fuera: NeoSDK no se interpone entre aplicaciones ni
posee sus datos. NeoServer y NeoID son opcionales según el producto: NeoReader es autónomo y no
necesita ninguno; NeoLists funciona con identidad local y sincronización propia, y solo enlaza
NeoID si el despliegue lo configura.

## Decisiones fundacionales

| Área | Decisión |
|---|---|
| Alcance | Integración compartida; no identidad, no gateway, no sincronización global |
| Implementación canónica | Rust (edition 2024, MSRV 1.90), workspace modular |
| Contratos | HTTP/OIDC/JSON versionados y neutrales al lenguaje; tests de conformidad compartidos |
| Otros lenguajes | Adaptadores delgados solo cuando exista un consumidor real (TypeScript/Android) |
| Identidad | Delegada en NeoID; autorización por permisos `permission` que calcula NeoID |
| Sesión de aplicación | La aplicación conserva su cookie/CSRF/persistencia; NeoSDK aporta primitivas |
| NeoServer | Dependencia opcional; cliente con capability/version negotiation y errores tipados |
| Offline-first/eventos | Fuera de las primeras fases; se decide con casos de uso reales y ADR |
| Seguridad | TLS obligatorio, sin `unsafe`, secretos fuera de logs, `cargo deny` en CI |
| Versionado | SemVer, `0.x` inestable con avisos, `1.0` con compatibilidad documentada |
| Licencia | Apache-2.0 |
| Identidad visual | Azul Neo `#1f5fa8`, símbolo geométrico y documentación técnica en español |

## Estructura

```text
NeoSDK/
├── README.md / CHANGELOG.md / CONTRIBUTING.md / SECURITY.md / AGENTS.md / LICENSE
├── Cargo.toml                 # workspace Rust (0.3.0, edition 2024)
├── crates/
│   ├── neosdk-core/           # errores, config, secretos, cripto, tipos
│   ├── neosdk-http/           # cliente HTTP seguro, reintentos, problem+json
│   ├── neosdk-oidc/           # RP OIDC/OAuth 2.0 genérico
│   ├── neosdk-neoid/          # perfil NeoID, scopes, claims, permisos
│   ├── neosdk-session/        # tokens opacos, cookies, CSRF y Origin
│   ├── neosdk-neoserver/      # cliente opcional de NeoServer
│   └── neosdk/                # fachada y features (`neoid`, `session`, `neoserver`, `http`)
├── fixtures/                  # vectores neutrales: oidc, neoid, http y clave de prueba
├── tools/conformance/         # ejecutor de fixtures y OP simulado
├── examples/                  # backend confidencial, flujo nativo y cliente NeoServer
├── xtask/                     # check-arch y check-lines
├── docs/                      # propósito, arquitectura, integraciones, seguridad, ADRs
└── .github/workflows/ci.yml
```

`neosdk-neoserver` es opt-in y no lo importa ningún otro módulo salvo la fachada cuando se activa
la feature `neoserver`. Ningún fichero `.rs` puede superar 600 líneas
(`cargo xtask check-lines`).

## Verificación local

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo run -q -p neosdk-conformance -- fixtures
cargo run -q -p xtask -- check-arch
cargo run -q -p xtask -- check-lines
cargo deny check
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

## Uso

La API detallada está en [docs/architecture/public-api.md](docs/architecture/public-api.md). El
flujo básico con NeoID es:

```rust
use neosdk::neoid::{ClientAuth, NeoIdClient, NeoIdConfig};
use neosdk::SecretString;

let client = NeoIdClient::discover(
    NeoIdConfig::new(
        "https://id.home.arpa",
        "neohub",
        ClientAuth::ConfidentialSecret(SecretString::new(secret)),
        "https://hub.home.arpa/v1/auth/callback",
    )
    .with_organization("homelab")
    .with_application_permissions(["neohub.app.read", "neohub.app.manage"]),
)
.await?;

let request = client.begin_authorization()?;
// La aplicación guarda request.state/nonce/pkce_verifier en su almacén y redirige a request.url.
```

La aplicación sigue siendo la dueña de su sesión, su base de datos, su UI y su política de
autorización; NeoSDK aporta las primitivas de integración. Ejemplos compilables en `examples/` y
fragmentos en [docs/examples.md](docs/examples.md).

## Licencia

Apache License 2.0. Consulta [LICENSE](LICENSE).
