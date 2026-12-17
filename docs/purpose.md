# Propósito y alcance

## Definición oficial

**NeoSDK es la biblioteca de integración compartida del ecosistema Neo.** Proporciona primitivas
seguras, probadas y versionadas para que aplicaciones y servicios independientes consuman los
contratos comunes del ecosistema —principalmente NeoID, la API de NeoServer cuando exista y
convenciones HTTP— sin duplicar implementaciones de protocolo ni acoplarse a un runtime central.

NeoSDK no es una plataforma: es una dependencia de compilación. Cada producto decide qué módulos
incluye, conserva su propia persistencia, su modelo de dominio, su interfaz y sus políticas de
sesión/negocio.

## Para qué existe

El ecosistema ya tiene varias implementaciones del mismo problema:

- NeoHub acaba de incorporar un RP OIDC en `neohub-identity`.
- NeoDNS tiene `neodns-auth` con `openidconnect`, sesiones opacas, cifrado y CSRF.
- NeoStore tiene `neostore-auth` con un cliente OIDC propio, sesiones y un flujo adicional para
  GitHub OIDC.
- NeoLists tiene `neolist-auth` con identidad local propia (Argon2id, JWT, refresh rotatorio) y un
  cliente OIDC de NeoID opcional para enlazar cuentas desde Android.
- Cualquier quinta aplicación volvería a resolver discovery, PKCE, `state`, `nonce`, JWKS,
  validación de ID token, refresh, UserInfo, cookies, cifrado de tokens y redacción.

Esa duplicación multiplica el coste de seguridad: un fallo en validación de tokens o en
rotación de refresh debe corregirse en tres repositorios. NeoSDK centraliza esas primitivas sin
convertirse en autoridad de identidad ni en almacén común.

Los problemas concretos que ataca son:

1. **Duplicación de protocolo y criptografía de aplicación**: OIDC/OAuth 2.0, validación RS256,
   JWKS, PKCE, estado de autorización, refresh rotatorio y logout.
2. **Políticas HTTP inconsistentes**: timeouts, límites de respuesta, reintentos, `problem+json`,
   cabeceras de correlación, redacción de secretos y errores tipados.
3. **Configuración frágil**: endpoints, issuer, cliente, scopes y secretos repartidos con nombres
   y validaciones distintas.
4. **Acoplamiento accidental a servicios**: lógica de NeoID o NeoServer mezclada con handlers y
   modelos de dominio, difícil de probar sin infraestructura.
5. **Evolución de contratos**: cada consumidor interpreta versiones, campos nuevos y errores a
   su manera, sin una política común de compatibilidad.
6. **Coste de entrada**: una aplicación nueva no tiene una guía ni primitivas reutilizables para
   autenticar, autorizar y comunicarse de forma segura.
7. **Deriva de seguridad entre lenguajes**: futuros clientes TypeScript o Kotlin reimplementan
   validaciones distintas de las del backend Rust.

## Responsabilidades del SDK

### Dentro del alcance

| Responsabilidad | Qué aporta | Qué no hace |
|---|---|---|
| Integración con NeoID | Construcción de URLs de autorización, PKCE S256, canje de código, validación de ID token, JWKS con caché/refresco, UserInfo, refresh rotatorio, revocación y logout | No emite identidades, no crea usuarios/roles, no decide autorización de negocio |
| Primitivas de sesión de aplicación | Generación de tokens opacos, hash, cookies helper, CSRF de doble envío y cifrado de secretos (`TokenCipher`); la comprobación de vida/expiración es política del host | No impone esquema SQL ni propiedad de tablas; la app posee su store |
| Autorización | Lectura normalizada de claims (`sub`, `org`, `org_id`, `permissions`, `aal`, `amr`, `auth_time`) y comprobación de permiso requerido | No define el catálogo de permisos de cada aplicación ni roles propios |
| Cliente HTTP | Builder con TLS estricto, timeouts, límites, `User-Agent`/versión, correlación, reintentos acotados e idempotentes, parseo `problem+json` | No es un proxy, no hace scraping ni sondeo de objetivos arbitrarios |
| Configuración | Tipos validados con fallo rápido, secretos redactados, overrides explícitos del host | No lee variables globales ocultas ni escribe configuración de la app |
| Errores y diagnóstico | Taxonomía estable, códigos, `source`, redacción en `Debug`/logs y errores tipados | No configura logging global ni expone PII/tokens |
| Integración con NeoServer | Cliente opcional de API versionada, capacidad/versión, paginación, ETag, errores y reintentos | No obliga a usar NeoServer ni define su servidor |
| Compatibilidad | Versión del SDK, capability negotiation, política de deprecación y tests de contrato | No garantiza compatibilidad con servicios que violen sus contratos |
| Distribución | Paquetes/crates versionados, ejemplos y documentación de API | No es un marketplace de plugins ni un runtime de componentes |

### Fuera del alcance

- **Proveedor de identidad**: contraseñas, MFA, recuperación, organizaciones, membresías, roles,
  clientes OAuth o sesiones SSO de NeoID.
- **Autoridad de autorización**: decidir si un usuario puede operar un recurso de negocio. El SDK
  comprueba que el principal tiene un permiso, pero la aplicación sigue siendo la autoridad sobre
  sus recursos.
- **Almacén compartido de usuarios o sesiones**: cada aplicación conserva sus tablas; el SDK no
  introduce una base de datos compartida ni un servicio de sesión central.
- **Gateway, proxy o bus de eventos**: no enruta tráfico entre aplicaciones ni se interpone en el
  camino crítico de otra aplicación.
- **Sincronización offline-first completa**: motor de conflictos, cola de cambios de negocio,
  resolución de versiones y planificación en segundo plano. Solo se ofrecerán primitivas
  acotadas si dos consumidores reales lo justifican con ADR.
- **Sistema de eventos/webhooks**: no hay broker, outbox ni firma de webhooks en las primeras
  fases; pertenece a los productos y a NeoServer.
- **Almacenamiento de secretos de usuario**: no guarda tokens en el repositorio ni en variables
  globales; ofrece traits para que el host use su almacén seguro (sesión cifrada en servidor, OS
  Keychain/Keystore, memoria para clientes públicos).
- **Interfaz de usuario**: componentes visuales y tokens son responsabilidad de NeoUI.
- **SDK genérico de utilidades**: nada entra en el SDK si solo lo usa una aplicación o si no
  tiene relación con la integración compartida.

## Qué proyectos lo utilizarán

| Proyecto | Lenguaje / plataforma | Necesidad | Uso previsto del SDK |
|---|---|---|---|
| **NeoHub** | Rust + Axum + PostgreSQL; React/TypeScript en consola | RP OIDC, sesión opaca, permisos `neohub.*`, cliente de servicios | Candidato piloto de `neoid`, `http` y primitivas de sesión |
| **NeoDNS** | Rust + Axum + SQLite/PostgreSQL según despliegue; web | Login NeoID, sesiones, permisos `neodns.*`, cliente Bind-agent | Candidato de `neoid`/OIDC y HTTP; su modelo de sesión se adapta |
| **NeoStore backend** | Rust + Axum + PostgreSQL; web Astro; Android Kotlin futuro | Login NeoID y GitHub OIDC, sesiones, RBAC propio, API pública | OIDC genérico + perfil NeoID; su RBAC y usuarios locales siguen en NeoStore |
| **NeoLists** | Rust + Axum + PostgreSQL; Android Kotlin/Compose offline-first | Identidad local propia; NeoID opcional enlazado por OIDC público; sync propio | OIDC público/loopback y validación de ID token cuando se configure NeoID; no usa el SDK para su sync ni para sustituir su identidad local |
| **NeoReader** | Rust standalone para Kindle | Sin backend, sin NeoID ni NeoServer hoy | No lo usa ahora; solo si añade servicios opcionales de lectura/sync |
| **Futuras apps y servicios** | Rust, TypeScript, Kotlin u otros | Integración común sin empezar de cero | Crate Rust o adaptador delgado sobre los contratos neutrales |

Regla de reutilización: una capacidad se extrae al SDK cuando al menos **dos consumidores**
reales la necesitan con el mismo contrato, o cuando un único consumidor la implementa en una
capa suficientemente aislada y se prevé un segundo uso claro. No se abstrae por anticipación.

## Criterios de éxito

- Una aplicación nueva puede iniciar OIDC con NeoID, validar tokens y construir un cliente
  NeoServer versionado usando documentación y ejemplos sin copiar código de otra aplicación.
- Los tests de conformidad contra NeoID simulado se comparten entre adaptadores y detectan
  regresiones de `state`, `nonce`, PKCE, firma, audiencia, organización y refresh rotatorio.
- Ningún consumidor necesita activar NeoServer para usar los módulos de identidad o HTTP.
- Una aplicación cliente no adquiere dependencias transitivas de negocio de otras aplicaciones.
- Las versiones pueden actualizarse de forma predecible con cambios documentados en CHANGELOG y
  una matriz de compatibilidad explícita.
- Los secretos y tokens nunca aparecen en logs, errores, URLs ni respuestas del SDK.
- NeoID sigue siendo la única fuente de identidad: no aparece ninguna tabla ni API de usuarios,
  contraseñas, organizaciones o roles en NeoSDK.

## Preguntas que este diseño deja cerradas

| Pregunta | Respuesta |
|---|---|
| ¿Qué es? | Biblioteca de integración compartida, no servicio |
| ¿Para qué existe? | Eliminar duplicación de OIDC/HTTP/sesión/errores y estabilizar contratos comunes |
| ¿Quién lo usará? | Principalmente Rust (NeoHub, NeoDNS, NeoStore); adaptadores delgados para TS/Kotlin cuando haya consumidor |
| ¿Qué ofrece? | OIDC/NeoID, primitivas de sesión/CSRF, cliente HTTP, config, errores, redacción, cliente opcional NeoServer |
| ¿Qué queda fuera? | Identidad, autorización de negocio, sesiones compartidas, gateway, UI, sync/eventos completos, secretos de usuario |
| ¿Cómo se integra con NeoID? | Consumiendo OIDC/OAuth 2.0, JWKS y UserInfo; nunca duplicando el OP |
| ¿Cómo se comunica con NeoServer? | Cliente HTTP opcional, versionado y con capability negotiation |
| ¿Cómo se amplía? | Módulos/features opt-in y adaptadores delgados sobre contratos neutrales; sin romper la fachada estable |
| ¿Cómo se distribuye y mantiene? | Workspace Rust con SemVer, tags, crates/paquetes en registro interno o crates.io cuando esté estable, CI con contrato congelado y ADR |
