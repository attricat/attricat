---
title: Budowanie rozszerzenia
description: Z czego składa się rozszerzenie Attricat, jak je zacząć i gdzie znaleźć przewodniki dla autorów.
---

Rozszerzenie to archiwum `.tar.zst` z plikiem `manifest.json` w katalogu głównym i plikami zadeklarowanymi w manifeście. Może zawierać:

- **Komponenty serwerowe**: komponenty WebAssembly, które obsługują zdarzenia katalogu, odpowiadają na polecenia z interfejsu rozszerzenia i wykonują długie operacje, takie jak importy i eksporty.
- **Interfejs kliencki** w stałych miejscach aplikacji webowej albo jako pełne strony: kontrybucje deklaratywne rysowane przez Attricat, natywny interfejs składany z komponentów zestawu UI Attricat w izolowanym Workerze albo interfejs w ramce z własnym HTML w izolowanej ramce.
- **Deklaracje**, na podstawie których działa host bez uruchamiania Twojego kodu: typy atrybutów, komórki tabeli, schematy konfiguracji i kontrakty zdarzeń.

Kod rozszerzenia nigdy nie działa we własnym procesie ani na stronie Attricat i może robić tylko to, na co [pozwolił](/pl/builders/extensions/) administrator obszaru roboczego.

## Utwórz projekt

Najszybciej uzyskasz działające rozszerzenie, generując je:

```sh
acli extension new inventory --id acme.inventory --name "Inventory" --with-server
cd inventory
pnpm install
pnpm test
pnpm package
acli extension validate dist/acme.inventory-0.1.0.tar.zst
```

Polecenie tworzy natywny interfejs z panelem, edytorem atrybutu i testem, a z `--with-server` także komponent serwerowy w Rust, który odpowiada na jedno polecenie. Pomiń `--with-server`, jeśli rozszerzenie ma tylko interfejs. Do zbudowania komponentu serwerowego potrzebne są cel Rust `wasm32-unknown-unknown` i `wasm-tools`. Następnie `acli extension dev` przeładowuje rozszerzenie na serwerze deweloperskim po każdej zmianie; zobacz [dokumentację CLI](/pl/reference/cli/).

## Przewodniki dla autorów

Przewodniki dla autorów rozszerzeń znajdują się w [SDK rozszerzeń Attricat](https://github.com/attricat/attricat-extension-sdk), obok opisywanych przez nie pakietów i ABI hosta. Są dostępne po angielsku:

| Przewodnik | Czego dotyczy |
| --- | --- |
| [Build an extension](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/build.md) | Części rozszerzenia, model bezpieczeństwa, pakowanie, testy lokalne i publikacja. Zacznij tutaj. |
| [Manifest reference](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/manifest.md) | Wszystkie pola `manifest.json`: uprawnienia, uprawnienia hosta, kontrybucje i deklaracje. |
| [Server runtime](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md) | Komponenty serwerowe: zdarzenia katalogu, odczyty i zapisy w katalogu, wywołania zewnętrzne, publikowane zdarzenia i webhooki. |
| [Native UI](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/native.md) | Karty, panele, okna, ustawienia i edytory atrybutów rysowane z komponentów zestawu UI. |
| [UI kit reference](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/ui-kit.md) | Wszystkie elementy zestawu UI z właściwościami, zdarzeniami i limitami. |
| [Client contributions](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/client.md) | Strony, panele i akcje w izolowanych ramkach, komórki tabeli i klienckie API katalogu. |
| [Operations and connectors](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/operations.md) | Długie operacje z punktami kontrolnymi do importów, eksportów i przesyłania plików, z harmonogramami i zadaniami konektorów w schematach. |
| [Export connectors](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/exports.md) | Synchronizacja marketplace'u lub sklepu internetowego z katalogiem. |

Rozszerzenie referencyjne [`attricat-extension-example`](https://github.com/attricat/attricat-extension-example) pokazuje, jak te elementy działają razem: oblicza numeryczne atrybuty z formuł i generuje dokumenty PDF, a do tego ma stronę warsztatu, akcję rekordu, komórkę tabeli, serwerową obsługę zdarzeń i operacje interaktywne.
