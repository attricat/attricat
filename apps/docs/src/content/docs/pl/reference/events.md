---
title: Dokumentacja zdarzeń
description: Zdarzenia katalogu rejestrowane przez Attricat przy każdej zmianie, ich koperta i gwarancje dostarczania.
---

Każda zmiana w katalogu zapisuje zdarzenie w tej samej transakcji bazy danych co sama zmiana i jej wpis audytu. Jeśli zmiana zostanie zapisana, zdarzenie również; jeśli się nie powiedzie, nie istnieje ani jedno, ani drugie.

Zdarzenia napędzają [przepływy pracy](/pl/builders/workflows/), [reguły](/pl/builders/rules/) i [procedury obsługi zdarzeń w rozszerzeniach](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md#handle-catalog-events). Nie są udostępniane jako publiczny strumień.

## Typy zdarzeń

| Typ | Rejestrowane, gdy |
| --- | --- |
| `record.created.v1` | Rekord zostaje utworzony. |
| `record.updated.v1` | Zapis (`PUT /v1/records/{id}`) zmienia wartości, relacje, tagi systemowe lub metadane systemowe rekordu. Edycja wartości przez `POST /records/{id}/values` lub `acli value` emituje zamiast tego `attribute_value.changed.v1`, a sama zmiana plików lub relacji ma własne zdarzenie, więc aby otrzymywać każdą zmianę wartości, subskrybuj także je. |
| `record.annotations_changed.v1` | Rozszerzenie zmienia tagi lub metadane rekordu we własnej przestrzeni nazw. |
| `record.deleted.v1` | Rekord zostaje usunięty. |
| `record.migrated.v1` | Rekord przechodzi na nowszą wersję schematu. |
| `record.published.v1` | Rekord zostaje opublikowany w kanale. |
| `record.unpublished.v1` | Publikacja rekordu zostaje wycofana. |
| `attribute_value.changed.v1` | Wartość atrybutu zostaje ustawiona, zastąpiona lub usunięta. |
| `attribute_value.restored.v1` | Wartość zostaje przywrócona z historii. |
| `relationship.changed.v1` | Cele relacji zostają dodane lub usunięte. |
| `blueprint.created.v1` | Schemat zostaje utworzony. |
| `blueprint.revision_created.v1` | Powstaje szkic nowej wersji schematu. |
| `blueprint.published.v1` | Wersja schematu zostaje opublikowana. |
| `blueprint.archived.v1` | Schemat rekordów zostaje zarchiwizowany i nie przyjmuje nowych rekordów. |
| `blueprint.restored.v1` | Zarchiwizowany schemat zostaje przywrócony. |
| `context.created.v1`, `context.updated.v1`, `context.deleted.v1` | Kontekst się zmienia. |
| `export.retry_requested.v1` | Operator prosi rozszerzenie eksportujące o ponowne wysłanie rekordu. |
| `webhook.received.v1` | Punkt końcowy webhooka rozszerzenia zachowuje ładunek żądania. |

Rozszerzenia publikują własne typy o nazwach `plugin.<extension-id>.<name>.vN`. Przestrzenie nazw `record`, `attribute_value`, `relationship`, `blueprint`, `context`, `export` i `webhook` są zarezerwowane.

Przyrostek wersji nigdy nie zmienia znaczenia. Niezgodny ładunek otrzymuje nowy typ `.vN`, a konsumenci subskrybują dokładnie te wersje, które rozumieją.

## Koperta

| Pole | Opis |
| --- | --- |
| `id` | UUID zdarzenia. Używaj go do deduplikacji. |
| `event_type` | Na przykład `record.updated.v1`. |
| `occurred_at` | Kiedy zmiana została zapisana. |
| `aggregate_kind`, `aggregate_id` | Co się zmieniło, np. `record` i jego UUID. |
| `correlation_id` | Wspólny dla wszystkiego, co wynikło z jednego żądania lub zadania. |
| `causation_id` | Zdarzenie, które bezpośrednio spowodowało to zdarzenie, jeśli istnieje. |
| `source_kind` | `api`, `worker`, `plugin` lub `system`. |
| `source_name` | Który producent, np. przepływ pracy (`workflow:<id>`) lub rozszerzenie (`extension:<extension-id>`). |
| `metadata`, `payload` | Obiekty JSON, każdy do 64 KiB. |

## Ładunki rekordów

Zdarzenia rekordów i wartości opisują, co się zmieniło, a nie cały rekord:

```json
{
  "record_id": "7f1c…",
  "blueprint_id": "a2d4…",
  "blueprint_version": 3,
  "facts": [{
    "attribute_id": "c9e0…",
    "attribute_code": "price",
    "context_id": "00000000-0000-4000-8000-000000000001",
    "context_code": "default",
    "relationship_target_record_id": null,
    "change_kind": "set",
    "before_value": 49.0,
    "after_value": 39.0
  }]
}
```

Aby działać na bieżącym stanie rekordu, odczytaj go; ładunek jest wyłącznie opisem zmiany.

### Które zmiany tworzą fakty

`facts` zawiera po jednym wpisie dla każdej wartości atrybutu, która faktycznie się zmieniła. Zapis, który pozostawia wartość bez zmian, nie dodaje dla niej faktu. [Wyzwalacze przepływów pracy](/pl/builders/workflows/#reaguj-tylko-na-wybrane-atrybuty) mogą filtrować po `attribute_code` za pomocą `attributes` i po `change_kind` za pomocą `change_kinds`.

- **Atrybuty skalarne:** `change_kind` to `set`, `replace` lub `remove`; `restore` w `attribute_value.restored.v1`. `record.created.v1` wymienia każdą wartość początkową, łącznie z domyślnymi i generowanymi, jako `set`.
- **Atrybuty relacji:** każdy dodany lub usunięty cel to osobny fakt z `change_kind` równym `relationship_add` lub `relationship_remove`, ustawionym `relationship_target_record_id` i identyfikatorem celu jako wartością. Zapis zmieniający tylko relacje tworzy `relationship.changed.v1`; zapis zmieniający też inne wartości, w tym wartość `default_from` wypełnianą przez tę zmianę, tworzy `record.updated.v1`.
- **Atrybuty plikowe:** przesłanie, podłączenie, zmiana kolejności lub usunięcie plików tworzy zdarzenie `attribute_value.changed.v1` z jednym faktem dla atrybutu. `change_kind` to `set`, `replace` lub `remove`, a wartościami są uporządkowane listy identyfikatorów plików.
- Zmiany tagów i metadanych systemowych nie są wartościami atrybutów i nie dodają faktów. Zamiast tego `record.created.v1` i `record.updated.v1` wymieniają tagi systemowe dodane przez zapis w `tags_added`, a usunięte w `tags_removed`. Puste listy są pomijane. [Wyzwalacze przepływów pracy](/pl/builders/workflows/#reaguj-tylko-na-dodane-lub-usunięte-tagi) mogą po nich filtrować.
- **Migracje:** `record.migrated.v1` nie zawiera `facts`. Jego ładunek wskazuje rekord, jego schemat, `source_version`, `target_version` i `migration_id`. Jeśli migracja usunęła relację lub zmieniła jej cele, `released_relationships` wymienia cele, których rekord już nie wskazuje, jako `attribute_code` i `target_record_ids` (najwyżej 100 na relację i 1000 na zdarzenie).

## Zmiany adnotacji rozszerzeń

`record.annotations_changed.v1` jest zapisywane, gdy rozszerzenie albo operator naprawiający jego przestrzeń nazw zmienia tagi lub metadane systemowe rekordu należące do tego rozszerzenia. Jego agregatem jest rekord, a ładunek wygląda tak:

```json
{
  "record_id": "7f1c…",
  "blueprint_id": "a2d4…",
  "blueprint_version": 3,
  "extension_id": "acme.enrich",
  "revision": 4,
  "tags_added": ["reviewed"],
  "tags_removed": [],
  "metadata_keys_set": ["score"],
  "metadata_keys_removed": []
}
```

Tagi i klucze to lokalne nazwy rozszerzenia, bez prefiksu `<extension-id>:`. `revision` liczy zmiany tej przestrzeni nazw w danym rekordzie. Naprawa przez operatora, która zastępuje nieprawidłową wartość przestrzeni nazw, dodaje też `replaced_namespace_value`. Te zmiany nie zapisują `record.updated.v1`.

## Prośby o ponowienie eksportu

`export.retry_requested.v1` jest zapisywane raz dla każdego rekordu, gdy ktoś [ponawia eksport](/pl/builders/extensions/#stan-eksportu). Jego agregatem jest rekord, a ładunek wygląda tak:

```json
{ "record_id": "7f1c…", "extension_id": "acme.shopify", "connection": "shop-eu" }
```

`connection` ma wartość `null` dla domyślnego miejsca docelowego rozszerzenia. Zdarzenie otrzymuje tylko rozszerzenie wskazane w `extension_id` i tylko wtedy, gdy któraś z jego procedur obsługi subskrybuje ten typ.

## Odebrane webhooki

`webhook.received.v1` jest zapisywane, gdy komponent rozszerzenia [zachowuje ładunek żądania webhooka](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md#receive-webhooks), w tej samej transakcji, która go zapisuje. Rodzaj jego agregatu to `webhook_receipt`, źródło to `system` o nazwie `webhook`, a ładunek wygląda tak:

```json
{
  "extension_id": "acme.orders",
  "webhook": "orders",
  "endpoint": "shop-eu",
  "receipt_id": "0b9e…",
  "dedupe_key": "delivery-4711",
  "received_at": "2026-11-20T10:15:00.123Z"
}
```

`dedupe_key` ma wartość `null`, gdy komponent go nie podał. Samego zachowanego ładunku nie ma w zdarzeniu: procedura obsługi odczytuje go przez `webhooks.receipt.get.v1` i `receipt_id` w ciągu 7 dni. Zdarzenie otrzymuje tylko rozszerzenie wskazane w `extension_id` i tylko wtedy, gdy któraś z jego procedur obsługi subskrybuje ten typ.

## Gwarancje dostarczania

- **Co najmniej raz.** Konsument może otrzymać to samo zdarzenie dwa razy, np. jeśli ulegnie awarii po wykonaniu pracy, ale przed zapisaniem dostarczenia. Twórz idempotentne procedury obsługi, oparte na identyfikatorze zdarzenia.
- **Bez kolejności.** Zdarzenia mogą docierać w innej kolejności niż ta, w której zostały zapisane.
- **Od teraz.** Nowy konsument zaczyna od bieżącej pozycji i nie otrzymuje starszych zdarzeń.
- **Ponowienia.** Nieudane dostarczenie jest ponawiane po 1, 2, 4, … sekundach, maksymalnie co 60, a po pięciu próbach staje się martwą wiadomością (dead letter). To wartości domyślne; zobacz [Praca w tle](/pl/reference/configuration/#praca-w-tle).

Wyszukiwanie i ponawianie martwych wiadomości opisuje [Monitorowanie](/pl/operate/monitoring/#nieudane-dostarczenia-zdarzeń).
