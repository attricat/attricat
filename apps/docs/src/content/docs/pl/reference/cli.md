---
title: Dokumentacja CLI
description: Klient wiersza poleceń acli, jego konfiguracja, uwierzytelnianie, pliki wejściowe i pełna lista poleceń.
---

`acli` to klient wiersza poleceń dla API Attricat, przeznaczony dla skryptów, zadań CI i agentów. Po powodzeniu wypisuje odpowiedź JSON z API bez zmian na standardowe wyjście. Błędy trafiają na standardowe wyjście błędów jako JSON. Każde polecenie ma wbudowaną pomoc: `acli --help` i `acli <group> --help`.

## Instalacja

Każde [wydanie](https://github.com/attricat/attricat/releases) publikuje pliki binarne `acli` dla systemu Linux (x86_64 i arm64) oraz macOS na procesorach Apple silicon w tej samej wersji co serwer. Zainstaluj najnowsze wydanie:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/attricat/attricat/releases/latest/download/acli-installer.sh | sh
```

Instalator umieszcza `acli` w `~/.local/bin` (lub `$XDG_BIN_HOME`). Aby zainstalować konkretną wersję, zamień `latest/download` na `download/v1.0.0` albo pobierz z wydania archiwum i jego sumę kontrolną `.sha256`. Używaj wersji `acli` zgodnej z wersją serwera; wypisuje ją `acli --version`.

`acli` jest też dołączony do obrazu kontenera:

```sh
docker run --rm -e ATTRICAT_API_URL -e ATTRICAT_TOKEN ghcr.io/attricat/attricat@sha256:… acli health
```

## Konfiguracja

| Ustawienie | Flaga | Zmienna środowiskowa | Opis |
| --- | --- | --- | --- |
| Adres serwera | `--server` | `ATTRICAT_API_URL` | Bazowy adres URL API razem z `/api`. Domyślnie `http://127.0.0.1:3000/api`. |
| Token | `--token`, `--token-stdin` | `ATTRICAT_TOKEN` | Osobisty token API. |
| Plik sesji | `--session-file` | `ATTRICAT_SESSION_FILE` | Przechowuje sesję przeglądarki między poleceniami. |
| Plik danych logowania | `--credentials-file` | `ATTRICAT_CREDENTIALS_FILE` | Miejsce, w którym `acli login` przechowuje tokeny. Domyślnie `$XDG_CONFIG_HOME/attricat/credentials.json` lub `~/.config/attricat/credentials.json`. |
| Adres aplikacji webowej | | `ATTRICAT_WEB_URL` | Adres główny (origin) aplikacji webowej, np. `https://attricat.example.com`, bez ścieżki. Gdy jest ustawiony, polecenia zapisanych wyszukiwań wypisują też krótki link do przeglądarki rekordów. |
| Pominięcie `.env` | `--no-env` | | Nie odczytuje `.env` z bieżącego katalogu. |

Domyślnie `acli` odczytuje `.env` z bieżącego katalogu, nie nadpisując zmiennych już ustawionych w powłoce.

Dane uwierzytelniające są wysyłane tylko przez HTTPS lub na adres loopback w lokalnym środowisku deweloperskim.

## Uwierzytelnianie

**W przeglądarce** (zalecane przy pracy w terminalu). Zaloguj się raz:

```sh
acli login
acli blueprint list
```

`acli login` otwiera aplikację webową w przeglądarce. Zaloguj się tam jak zwykle, hasłem lub przez dostawcę tożsamości obszaru roboczego, sprawdź, czy strona pokazuje ten sam kod co terminal, i zatwierdź. `acli` zachowuje wtedy osobisty token API dla tego serwera i wysyła go z każdym poleceniem, które nie dostało innych danych uwierzytelniających. Token ma Twoje uprawnienia w obszarze roboczym, jest ważny 30 dni i pojawia się w **Profil → Osobiste tokeny API** jako `acli on <host>`; zatwierdzenie wymaga uprawnienia `tokens.manage`. Uruchom ponownie `acli login`, aby zastąpić token przed jego wygaśnięciem.

Gdy przeglądarka działa na innym komputerze, na przykład przy pracy przez SSH, użyj `acli login --device`: polecenie wypisuje adres i kod do wpisania w dowolnej przeglądarce, a następnie czeka na zatwierdzenie. `--no-browser` wypisuje adres zamiast go otwierać, gdy przeglądarka jest na tym samym komputerze.

`acli logout` unieważnia zapisany token i go usuwa. Plik danych logowania jest tworzony z trybem `0600`; nie dodawaj go do repozytorium ani go nie udostępniaj.

**Tokenem** (zalecane w automatyzacji). Utwórz osobisty token API w aplikacji webowej w **Profil → Osobiste tokeny API**, a następnie:

```sh
export ATTRICAT_TOKEN=cat_pat_…
acli blueprint list
```

Zamiast `--token` wybieraj `ATTRICAT_TOKEN` lub `--token-stdin`, ponieważ `--token` pozostawia sekret w historii powłoki i na liście procesów.

`--token-stdin` czyta całe standardowe wejście, więc nie można go łączyć z flagą polecenia, która również je czyta, na przykład `--password-stdin`, `--value-stdin`, `--client-secret-stdin` czy `--stdin`; `acli` odrzuca takie połączenie z kodem `invalid_input`. W tych poleceniach użyj `ATTRICAT_TOKEN`.

**Sesją z hasłem.** Zaloguj się raz i zachowaj sesję w pliku:

```sh
acli --session-file ~/.acli-session auth discover acme.example
printf '%s' "$PASSWORD" | acli --session-file ~/.acli-session auth login acme.example --email you@acme.example --password-stdin
acli --session-file ~/.acli-session blueprint list
```

`auth login` wymaga identyfikatora obszaru roboczego tylko wtedy, gdy Twoje konto należy do kilku obszarów roboczych. Przy logowaniu dwuetapowym dodaj `--two-step-code-stdin` i podaj kod z aplikacji uwierzytelniającej lub kod odzyskiwania w wierszu po haśle:

```sh
printf '%s\n%s\n' "$PASSWORD" "$CODE" | acli --session-file ~/.acli-session auth login --email you@acme.example --password-stdin --two-step-code-stdin
```

Plik sesji zawiera tylko pliki cookie sesji i CSRF, jest tworzony z trybem `0600` i usuwany przy `auth logout`. Nie dodawaj go do repozytorium ani go nie udostępniaj. Podany token zawsze ma pierwszeństwo przed plikiem sesji, a każde z nich ma pierwszeństwo przed tokenem zapisanym przez `acli login`.

## Wyjście i kody wyjścia

Polecenia, które pobierają pliki, artefakty lub metryki, wymagają `--output <path>` i po powodzeniu wypisują `null`, dzięki czemu standardowe wyjście zawsze zawiera JSON.

Polecenia listujące wypisują `{"items": [...]}`. Lista zwracana stronami ma też `next_cursor`: podaj go w `--cursor`, aby pobrać kolejną stronę, aż będzie równy `null`.

| Kod wyjścia | Znaczenie |
| --- | --- |
| `0` | Powodzenie. |
| `2` | Nieprawidłowe dane wejściowe lub konfiguracja. |
| `3` | Nie udało się połączyć z serwerem. |
| `4` | API zwróciło błąd. |
| `5` | API zwróciło nieprawidłowy JSON lub odpowiedź przekraczającą limit rozmiaru. |
| `6` | `record migrate-bulk` nie przetworzyło wszystkich rekordów: część się nie powiodła lub została pominięta w wykonaniu innym niż próbne. Podsumowanie i tak trafia na standardowe wyjście. |
| `7` | `blueprint pull --check` znalazło pliki, których brakuje lub które różnią się od serwera. Podsumowanie i tak trafia na standardowe wyjście. |

```json
{ "error": { "code": "invalid_blueprint_definition", "message": "blueprints must define at least one attribute", "status": 422 } }
```

Gdy API zwraca szczegóły w formie czytelnej dla maszyn (na przykład naruszenia kontroli lub konflikt klucza unikalnego), obiekt błędu zawiera je bez zmian w polu `details`.

## Argumenty JSON

Opcje przyjmujące dane strukturalne (`--permissions`, `--entries`, `--filters`, `--relationship-tree-facets`, `--relationship-filters`, `--relationships`, `--files`, `--selected-target-ids`, `--include-ids`, `--values`, `--discard-attributes`, `--configuration`, `--body`, `--payload`, `--input`, `--state`, `--operations`, `--data`, `--layout`, `--patch`, `--parameters`, `--destination`, `--draft-values`, `--system-tags`, `--system-metadata`) akceptują JSON podany bezpośrednio albo ścieżkę do pliku JSON.

Polecenia schematów, atrybutów wielokrotnego użytku, przepływów pracy i reguł przyjmują `--file <path>` lub `--stdin` i wysyłają YAML bez zmian.

## Pliki wartości

`record create --values`, `record update --values` i `value append --file` odczytują YAML:

```yaml
values:
  - kind: scalar
    attribute_code: title
    value: Linen shirt

  - kind: scalar
    attribute_code: order_cutoff
    value: {time: '09:30:00', time_zone: Europe/Warsaw}

  - kind: relationship
    attribute_code: categories
    target_record_id: '00000000-0000-0000-0000-000000000004'
```

Każdy wpis wskazuje atrybut przez `attribute_code` lub `attribute_id`. Wartości skalarne używają natywnych typów YAML: ciągów znaków, liczb dziesiętnych, liczb całkowitych, wartości logicznych (`true` lub `false`), dat i dat z godziną w formacie RFC 3339. Ujmij w cudzysłów ciąg znaków, który YAML odczytałby jako inny typ, np. UUID zaczynający się od cyfr albo `'09:30:00'`. Wartość bez kontekstu trafia do kontekstu domyślnego. Aby wybrać inny, przekaż `--context-id` dla całego pliku lub ustaw `context_id` we wpisie.

Pliki zastępowania i usuwania relacji (`value replace-relationships`, `value remove-relationships`, `record update --relationships`):

```yaml
relationships:
  - attribute_code: categories
    target_record_ids: ['00000000-0000-0000-0000-000000000004']
```

`replace` ustawia listę jako pełny zbiór; `remove` odłącza tylko wymienione cele.

Usuwanie nadpisań w kontekstach (`record update --remove-values`):

```yaml
remove_values:
  - attribute_code: subtitle
```

Pliki kontekstów (`context create --file`):

```yaml
code: PL
parent_id: '00000000-0000-4000-8000-000000000001'  # omit for a top-level context

data:
  language: pl
```

## Polecenia

### Stan i uwierzytelnianie

```sh
acli health [live | ready | system]
acli login [--device | --no-browser]
acli logout
acli auth discover <workspace-identifier>
acli auth login [<workspace-identifier>] --email <email> --password-stdin [--two-step-code-stdin]
acli auth session | renew | logout
acli auth password-reset --email <email>
acli auth password-reset-confirm --reset-token-stdin --password-stdin
acli auth preferences --time-zone <iana-zone> | --clear-time-zone
acli auth display-name <name>
acli auth avatar set --file avatar.png
acli auth avatar remove
acli auth access --permission <code> --kind record|blueprint|context --id <id> [--id <id> ...]
acli auth sample-logins [--login-identifier <identifier>]
acli token list
acli token create --label <label> --permissions <json> [--expires-at <rfc3339>]
acli token create --generator [--expires-at <rfc3339>]
acli token revoke <token-id>
```

`auth password-reset-confirm` czyta ze standardowego wejścia dwa wiersze: token resetowania, a potem nowe hasło.

### Schematy

```sh
acli blueprint list [--include-drafts] [--include-archived]
acli blueprint catalogue
acli blueprint create --file product.yaml
acli blueprint validate [--blueprint-id <id>] --file product.yaml
acli blueprint create-version <blueprint-id> --file product-v2.yaml
acli blueprint list-versions <blueprint-id>
acli blueprint publish <blueprint-id> <version>
acli blueprint archive <blueprint-id>
acli blueprint restore <blueprint-id>
acli blueprint get <blueprint-id>
acli blueprint get-version <blueprint-id> <version>
acli blueprint resolve <code> [--version <version>] [--include-drafts]
acli blueprint migration-impact <blueprint-id> <version>
acli blueprint safe-migration-batch <blueprint-id> <version> [--archive-removed-values]
acli blueprint migration-batches <blueprint-id>
acli blueprint sequences <blueprint-id>
acli blueprint advance-sequence <blueprint-id> <attribute-code> <next-value> [--period <period>]
acli blueprint publish-records <blueprint-id> <version> --context-id <channel>
acli blueprint publish-records-all <blueprint-id> <version>
acli blueprint pull [--dir <directory>] [--code <code> ...] [--include-drafts] [--check]

acli reusable-attribute list [--include-drafts]
acli reusable-attribute filter-fields --blueprint <code>
acli reusable-attribute create --file gtin.yaml
acli reusable-attribute validate [--definition-id <definition-id>] --file gtin.yaml
acli reusable-attribute create-version <definition-id> --file gtin-v2.yaml
acli reusable-attribute publish <revision-id>
acli reusable-attribute apply <record-id> --revision-id <revision-id>
acli reusable-attribute group list
acli reusable-attribute group create --code <code> --name <name> [--position <n>] --attribute <namespace:code> [--attribute <namespace:code> ...]
acli reusable-attribute group update <group-id> [--name <name>] [--position <n>] [--attribute <namespace:code> ...]
acli reusable-attribute group delete <group-id>
acli reusable-attribute group apply <record-id> <group-id>
```

`safe-migration-batch` odrzuca wersję, dopóki `migration-impact` wymienia `blockers`, czyli zmiany w wersji, za którymi rekordy nie mogą podążyć automatycznie. Odrzuca też wersję, która usuwa atrybuty nadal mające wartości; gdy `migration-impact` zwraca `requires_removal_disposition`, dodaj `--archive-removed-values`, aby zarchiwizować te wartości. `reusable-attribute filter-fields` wypisuje atrybuty wielokrotnego użytku, które Przeglądarka oferuje jako filtry dla rekordów schematu.

#### Schematy w repozytorium

`blueprint pull` zapisuje najnowszą opublikowaną definicję każdego schematu w `<dir>/<code>.yaml` (domyślnie w katalogu `blueprints`), dokładnie w takiej postaci, w jakiej przechowuje ją API, aby schematy zmienione w aplikacji internetowej można było zatwierdzić razem z resztą plików. Pliki innych schematów pozostają bez zmian. `--code` ogranicza pobieranie do wybranych schematów, a `--include-drafts` pobiera najnowszą wersję, nawet jeśli jest szkicem. Podsumowanie JSON wymienia dla każdego schematu `version`, `status`, `path` i `change` (`created`, `updated` lub `unchanged`). Z `--check` nic nie jest zapisywane, a polecenie kończy się kodem `7`, gdy plik nie istnieje lub się różni.

### Konteksty

```sh
acli context list
acli context get <code>
acli context create --code <code> [--parent-id <id>] [--data <json>]
acli context create --file context.yaml
acli context update <context-id> --parent-id <id> --data <json>
acli context delete <context-id>
```

### Rekordy i wartości

```sh
acli record create --blueprint <code> [--version <n>] [--values values.yaml] [--files <json-or-file>] [--context-id <id>] [--system-tags <json>] [--system-metadata <json>]
acli record get | form | delete | duplicate | export-status <record-id>
acli record get <record-id> --include owned_records
acli record duplicate <record-id> --preview
acli record duplicate <record-id> --values '[{"kind": "scalar", "attribute_code": "sku", "context_id": null, "value": "SKU-2"}]'
acli record labels --record-id <id> [--record-id <id> ...]
acli record update <record-id> [--values f.yaml] [--relationships f.yaml] [--remove-values f.yaml] [--context-id <id>] [--system-tags <json>] [--system-metadata <json>] [--expected-updated-at <t>]
acli record batch --operations <json-or-file>
acli record preview <record-id> [--relationship-depth <n>] [--relationship-limit <n>]
acli record resolved-preview <record-id> --context-id <id>
acli record search --blueprint <code> [--query <text>] [--filters <json>] [--version <n>] [--sort-field <f> [--sort-direction asc|desc] [--sort-context-code <code>]] [--size <n>] [--cursor <c>] [--include-total] [--outdated] [--system-tags <json>] [--relationship-tree-facets <json>] [--relationship-filters <json>] [--export-extension-id <id> [--export-connection <name>] --export-status <state>] [--data-quality open|acknowledged|clean] [--context-code <code>] [--omit-blueprint] [--omit-previews]
acli record system-tags --blueprint <code> [--version <n>] [--prefix <text>] [--limit <n>]
acli record facet-children --blueprint <code> --context-id <id> [--version <n>] [--query <text>] [--source-relationship-field <f>] [--hierarchy-field <f>] [--parent-id <id>] [--cursor <c>] [--selected-target-ids <json>] [--include-ids <json>]
acli record list --blueprint <code> --related-from <record-id> --relationship <attribute> [--limit <n>] [--cursor <c>]
acli record incoming-relationships <record-id> --relationships <json> [--size <n>] [--cursor <c>]
acli record hierarchy <record-id> --context-id <id> --field <relationship>
acli record changes | value-history <record-id> [--limit <n>] [--cursor <next_cursor>]
acli record movements <record-id> [--cursor <next_cursor>] [--limit <n>]
acli record restore-value <record-id> <history-id> [--expected-updated-at <t>]
acli record migrate <record-id> [--values <json-or-file>] [--relationships <json-or-file>] [--discard-attributes <json-or-file>] [--expected-updated-at <t>]
acli record transitions <record-id> [--context-id <id>]
acli record transition <record-id> --attribute <status> --to <option> [--context-id <id>] [--expected-updated-at <t>]
acli record unlock <record-id> --attribute <status> --to <option> --expected-updated-at <t> [--context-id <id>]
acli record approvals | retention-holds <record-id> [--cursor <next_cursor>]
acli record comment list <record-id> [--cursor <next_cursor>]
acli record comment add <record-id> --body <text>
acli record comment count <record-id>
acli record comment edit <record-id> <comment-id> --body <text> --revision <n>
acli record rule list | finding-count <record-id>
acli record rule findings | runs <record-id> [--limit <n>] [--cursor <next_cursor>]
acli record migrate-bulk --blueprint <code> --from-version <n> [--size <n>] [--dry-run]
acli record publication list <record-id>
acli record publication publish | unpublish <record-id> --context-id <channel>
acli record publication publish-all | readiness <record-id>
acli record publication status --record-id <id> [--record-id <id> ...]

acli value current <record-id>
acli value append <record-id> --file values.yaml [--context-id <id>] [--expected-updated-at <t>]
acli value replace-relationships | remove-relationships <record-id> --file relationships.yaml [--context-id <id>]
```

`record get --include owned_records` zwraca formularz rekordu z zagnieżdżonymi [rekordami składowymi](/pl/reference/blueprint/#rekordy-składowe), tak jak [`?include=owned_records`](/reference/api-operations/operations/get_records_record_id/); bez `--include` zwraca sam rekord. `record delete` usuwa też rekordy składowe rekordu.

`record batch` przyjmuje tablicę JSON z operacjami tworzenia, aktualizacji i usuwania, podaną bezpośrednio lub w pliku, i zapisuje wszystkie albo żadną. Format operacji opisuje sekcja [Zmiany wsadowe](/reference/api-operations/operations/post_records_batch/).

Z `--expected-updated-at` zapis kończy się błędem zamiast nadpisać rekord zmieniony po tej chwili. `record transition` zmienia status tak jak aplikacja webowa, więc obowiązują reguły przepływów i zatwierdzeń; `record unlock` wymaga uprawnienia `records.unlock`. Listy komentarzy, zatwierdzeń i blokad retencji są posortowane od najnowszych: aby pobrać kolejną stronę, podaj `next_cursor` bieżącej strony w `--cursor`.

`record rule` pokazuje reguły rekordu, ich ustalenia i wykonania każdemu, kto może odczytać rekord; polecenia `rule` wymagają uprawnienia `rules.read`, podobnie jak `record search --data-quality`. Sortowanie według statusu publikacji wymaga podania kanału w `--sort-context-code`. `record system-tags` wypisuje tagi systemowe rekordów schematu, od najczęściej używanych.

### Pliki

```sh
acli file upload <record-id> <attribute-code> --file a.png [--file b.png] [--context-id <id>]
acli file stage-upload <blueprint-id> <attribute-code> --file a.png [--file b.png] [--context-id <id>]
acli file set-references <record-id> <attribute-code> [--file-id <id> ...] [--expected-file-id <id> ...] [--context-id <id>]
acli file get <file-id>
acli file retention-hold list <file-id>
acli file retention-hold create <file-id> --days <n> --reason <text>
acli file retention-hold release <file-id> <hold-id>
acli file download-original <file-id> --output original.bin [--range 'bytes=0-1023']
acli file download-variant <file-id> thumbnail|display --output preview.webp [--range 'bytes=0-1023']
```

`stage-upload` przesyła pliki, zanim rekord powstanie; zwrócone identyfikatory plików przekaż do `record create --files`, na przykład `[{"attribute_code":"manual","file_ids":["<file-id>"]}]`. `set-references` zastępuje pliki, do których odwołuje się atrybut, w podanej kolejności, i kończy się błędem, jeśli `--expected-file-id` nie wymienia dokładnie obecnych. Blokady retencji wymagają uprawnienia `files.hold`.

### Zapisane wyszukiwania

```sh
acli saved-view list [--query <text>]
acli saved-view get <id>
acli saved-view create --name <name> --state <json> [--visibility private|workspace] [--description <text>]
acli saved-view update <id> [--name <name>] [--state <json>] [--visibility private|workspace] [--description <text>]
acli saved-view delete <id>
acli saved-view link --state <json>
acli saved-view get-link <id>
```

Stan musi zawierać co najmniej kod schematu, np. `{"blueprint":"product","query":"linen"}`. `update` zachowuje pominięte pola.

### Powiadomienia

Polecenia działają na [skrzynce powiadomień](/pl/guides/inbox/) zalogowanego użytkownika.

```sh
acli notification list [--unread] [--cursor <next_cursor>]
acli notification count
acli notification get <id>
acli notification read <id>
acli notification unread <id>
acli notification read-all [--up-to <rfc3339>]
acli notification delete <id>
```

`delete` usuwa trwale. `read-all --up-to` oznacza tylko powiadomienia utworzone do tej chwili, więc te, które przyszły po wyświetleniu listy, pozostają nieprzeczytane. `list` zwraca po 30 powiadomień na stronę; aby pobrać kolejną, podaj `next_cursor` w `--cursor`.

### Tłumaczenia

```sh
acli lexicon list [--language <znacznik>]
acli lexicon set --key <tekst> --language <znacznik> --text <tekst> [--context <tekst>] [--plural-category <kategoria>]
acli lexicon delete --key <tekst> --language <znacznik> [--context <tekst>] [--plural-category <kategoria>]
acli lexicon export --language <znacznik>
acli lexicon import --file <lexicon.json|lexicon.yaml> [--replace]
acli lexicon report [--language <znacznik>]...
```

`--plural-category` to `zero`, `one`, `two`, `few`, `many` lub `other` (domyślnie) i musi być używana przez dany język. `export` wypisuje plik, który przyjmuje `import`; `--replace` usuwa wpisy języka, których nie ma w pliku. Powtórz `--language`, aby objąć raportem kilka języków; domyślnie raport obejmuje angielski i każdy język, który ma wpisy. Zmiany wymagają uprawnienia `blueprints.write`. Zobacz [Tłumaczenie etykiet](/pl/builders/translations/).

### Reguły i przepływy pracy

```sh
acli rule list [--blueprint-id <id>]
acli rule get <rule-id>
acli rule revisions <rule-id>
acli rule revision <rule-id> <version>
acli rule validate | create --blueprint-id <id> [--context-id <id>] --file rule.yaml
acli rule update <rule-id> [--accept-existing-violations] --file rule.yaml
acli rule enable <rule-id> [--accept-existing-violations]
acli rule disable <rule-id>
acli rule run-now <rule-id> --idempotency-key <key> [--record-id <id>] [--dry-run [--definition-file rule.yaml | --definition-stdin]]
acli rule run-list [--rule-id <id>] [--record-id <id>] [--scope all-records|record] [--limit <n>] [--cursor <next_cursor>]
acli rule run-get <run-id>
acli rule run-replay <run-id>
acli rule findings [--record-id <id>] [--rule-id <id>] [--blueprint-id <id>] [--context-id <id>] [--severity info|warning|error|critical] [--state open|acknowledged|resolved] [--unresolved] [--limit <n>] [--cursor <next_cursor>]
acli rule finding-count [--record-id <id>] [--rule-id <id>] [--blueprint-id <id>] [--context-id <id>] [--severity <severity>] [--state <state> | --include-resolved]
acli rule recheck --record-id <id> --idempotency-key <key>
acli rule acknowledge <finding-id>
acli rule acknowledge-many --finding-id <id> [--finding-id <id> ...]
acli rule acknowledge-many --matching [--record-id <id>] [--rule-id <id>] [--blueprint-id <id>] [--context-id <id>] [--severity <severity>]

acli workflow validate | create --file workflow.yaml
acli workflow list | get <workflow-id> | list-versions <workflow-id>
acli workflow get-version <workflow-id> <version>
acli workflow create-version <workflow-id> --file workflow.yaml
acli workflow publish | enable <workflow-id> <version>
acli workflow disable <workflow-id>
acli workflow run-now <workflow-id> --record-id <id> --idempotency-key <key>
acli workflow run-list [--limit <n>] [--cursor <next_cursor>]
acli workflow run-targets <run-id>
acli workflow run-replay <run-id>
```

### Agent

```sh
acli agent conversation list [--record-id <id> [--context-id <id>] | --all] [--cursor <cursor>]
acli agent conversation search [--query <text>] [--record-id <id> [--context-id <id>] | --all] [--cursor <cursor>]
acli agent conversation create [--title <title>] [--record-id <id> [--context-id <id>]]
acli agent conversation get | delete <conversation-id>
acli agent conversation rename <conversation-id> --title <title>
acli agent message list <conversation-id>
acli agent message send <conversation-id> --content <text> [--attachment-id <id> ...] [--follow]
acli agent upload <conversation-id> --file notes.pdf [--file photo.jpg]
acli agent run list <conversation-id>
acli agent run events <run-id> [--last-event-id <id>]
acli agent approval list [--conversation-id <id>]
acli agent approval approve | reject <tool-call-id>
acli agent smart-fill --record-id <id> --content <text> [--default-context] [--context-id <id>] [--conversation-id <id>] [--draft-values <json>] [--attachment-id <id> ...]
```

`run events` i `message send --follow` wypisują jeden wiersz JSON na każde zdarzenie wykonania, aż wykonanie się zakończy, i wznawiają odczyt od miejsca przerwania, jeśli serwer zamknie strumień. Każdą zmianę zaproponowaną przez agenta zatwierdź lub odrzuć poleceniem `approval approve` albo `approval reject`. Zobacz [Agenci i zatwierdzenia](/pl/guides/agents/).

### Obszar roboczy

```sh
acli workspace member list
acli workspace member set-state <member-id> --state active|inactive
acli workspace member grant <member-id> --role-id <id> --scope-type workspace|blueprint-family|record|context-subtree --scope-target-id <id>
acli workspace member revoke-grant <member-id> <grant-id>
acli workspace member transfer-ownership <member-id>
acli workspace role list | permission list | assignable-role list
acli workspace role create --code <code> --permissions <json>
acli workspace role update <role-id> --code <code> --permissions <json>
acli workspace role duplicate <role-id> --code <code>
acli workspace role retire <role-id> [--replacement-role-id <id>]
acli workspace invitation list
acli workspace invitation create --email <email> --role-id <id> --scope-type workspace|blueprint-family|record|context-subtree --scope-target-id <id> --expires-at <rfc3339>
acli workspace invitation revoke <invitation-id>
acli workspace invitation accept --secret-stdin
acli workspace user create --email <email> [--display-name <name>] [--invite-role-id <id> --scope-type workspace|blueprint-family|record|context-subtree --scope-target-id <id> --expires-at <rfc3339>]
acli workspace user set-password --onboarding-secret-stdin --invitation-secret-stdin --password-stdin
acli workspace navigation get | sidebar
acli workspace navigation set --entries <json> [--sections <json>]
acli workspace agent get
acli workspace agent set [--bulk-edits per-proposal|per-record] [--bulk-edit-max-records <1-5000>]
acli workspace tag-color list
acli workspace tag-color set <tag> gray|blue|teal|green|yellow|orange|red|purple|pink
acli workspace tag-color reset <tag>
acli workspace reset-catalog --dry-run | --confirm <login-identifier>
acli workspace publication-channel list
acli workspace publication-channel set <context-id> --enabled true|false [--required-rule-code <code> ... | --clear-required-rule-codes] [--require-valid-record true|false]
acli workspace grant-target list workspace|blueprint-family|record|context-subtree
acli workspace token-permission list
acli directory list
acli directory user <user-id>
acli team list
acli team create --code <code> --name <name> [--member <user-id> …]
acli team update <team-id> [--name <name>] [--member <user-id> … | --clear-members]
acli team delete <team-id>
acli audit list [--limit <n>] [--cursor <next_cursor>] [--occurred-after <t>] [--occurred-before <t>] [--actor-user-id <id>] [--action-category <c>] [--target-type <t>] [--executor-type human|agent] [--agent-run-id <id>] [--agent-tool-call-id <id>]
```

`workspace user set-password` czyta ze standardowego wejścia trzy wiersze: sekret wdrożeniowy, sekret zaproszenia, a potem hasło.

`workspace reset-catalog` (`workspace.manage`) przywraca katalog obszaru roboczego do stanu nowego obszaru, aby można było ponownie zastosować pakiet rozwiązań; zobacz [Zacznij od nowa](/pl/builders/solution-packs/#zacznij-od-nowa). `--dry-run` wypisuje, ile wierszy straciłaby każda tabela, i niczego nie zmienia. `--confirm` przyjmuje identyfikator logowania obszaru roboczego i wymaga serwera działającego w trybie konfiguracji (`ATTRICAT_SETUP_MODE=true`); resetu nie można cofnąć.

### Rozszerzenia

```sh
acli extension registry list | discover
acli extension registry add --source <owner/repository>
acli extension registry remove <registry-id>
acli extension registry get <owner> <repository>
acli extension list
acli extension runtime [--blueprint-id <id> --blueprint-version <n>]
acli extension get | enable | disable | remove <extension-id>
acli extension install --owner <o> --repository <r> --release-id <github-release-id>
acli extension sideload --file extension.tar.zst
acli extension new <directory> --id <extension-id> [--name <name>] [--sdk <path>] [--with-server]
acli extension validate [<directory-or-archive>]
acli extension dev <extension-id> [--bundle dist/ui.js] [--component dist/server.wasm] [--build <command>] [--watch <path>]... [--once]
acli extension upgrade <extension-id> --owner <o> --repository <r> --release-id <id>
acli extension upgrade <extension-id> --file extension.tar.zst
acli extension configure <extension-id> --configuration <json>
acli extension grant <extension-id> --grant-kind capability|host_permission|event_publish|event_subscribe --grant-id <id> [--destination <host:port>]
acli extension revoke <extension-id> --grant-kind <grant-kind> --grant-id <grant-id>
acli extension quarantine <extension-id> --diagnostic-code <code>
acli extension workspace-mode --enabled true|false
acli extension artifact <extension-id> <contribution-id> --output <path>
acli extension storage <extension-id> <contribution-id> <release-id> --body <json-or-file>
acli extension command <extension-id> <contribution-id> --release-id <id> --command-id <id> --payload <json-or-file>
acli extension operation start <extension-id> --operation-id <id> --input <json> --idempotency-key <key> [--input-file-id <id>] [--destination <json>]
acli extension operation list
acli extension operation get | artifacts | deliveries | cancel | replay <run-id>
acli extension operation download <run-id> <artifact-id> --output <path>
acli extension run list [--extension-id <id>]
acli extension run get | cancel <run-id> [--own]
acli extension run download <run-id> <artifact-id> --output <path> [--own]
acli extension annotations namespace|adopt <extension-id>
acli extension annotations repair <extension-id> <record-id> --patch <json>
acli extension schedule list
acli extension schedule create <extension-id> --operation-id <id> --input <json> [--input-file-id <id>] [--destination <json>] --interval-seconds <60-2592000>
acli extension schedule update <schedule-id> --enabled true|false --interval-seconds <n>
acli extension connector-job list <blueprint-id>
acli extension connector-job run <job-id> --idempotency-key <key>
acli extension connector-job resync <job-id> --idempotency-key <key> [--record-id <id> ... | --status pending|retrying|uncertain|rejected|synced|withdrawn]
acli extension run start <extension-id> <contribution-id> --release-id <id> --operation-id <id> --input <json> --idempotency-key <key> --blueprint-id <id> --blueprint-version <n> [--context-id <id>] --record-id <id> [--record-id <id> ...]
acli extension connection list <extension-id>
acli extension connection create <extension-id> --connection <name> --kind <kind> --display-name <name> --grant-type refresh-token|client-credentials|device-code|authorization-code --token-url <url> --client-id <id> [--device-authorization-url <url>] [--authorization-url <url>] [--scope <scope>] [--parameters <json>] [--client-secret-stdin] [--refresh-token-stdin]
acli extension connection update <extension-id> <connection> [--display-name <name>] [--token-url <url>] [--device-authorization-url <url>] [--authorization-url <url>] [--scope <scope>] [--parameters <json>] [--client-secret-stdin] [--refresh-token-stdin]
acli extension connection delete | device-authorization | poll | authorize | test <extension-id> <connection>
acli extension connection exchange-code <extension-id> <connection> --code <code> --redirect-uri <url> [--code-verifier <verifier>]
acli extension export summary
acli extension export status <extension-id> [--connection <name>] [--status <state>] [--cursor <next_cursor>] [--limit <n>]
acli extension export retry <extension-id> [--connection <name>] [--record-id <id> ...] [--status <state>] [--run --idempotency-key <key>]
acli extension export preview <extension-id> <export-id> --record-id <id> [--connection <name>]
acli extension budget list <extension-id>
acli extension budget set <extension-id> <host-permission-id> --requests <n> --per-seconds <n>
acli extension budget reset <extension-id> <host-permission-id>
acli extension webhook list <extension-id>
acli extension webhook create <extension-id> --webhook <webhook-id> --endpoint <name>
acli extension webhook rotate | delete <extension-id> <endpoint>
acli extension secret list <extension_id>
acli extension secret set <extension_id> <name> --value-stdin
acli extension secret delete <extension_id> <name>
acli extension layout get
acli extension layout set --layout <json-or-file>
```

`extension new` tworzy rozszerzenie z natywnym interfejsem w nowym katalogu i nie wymaga serwera; z `--sdk` jego pakiety są linkowane do lokalnej kopii SDK. `extension dev` wymaga serwera deweloperskiego z włączonymi narzędziami deweloperskimi: wgrywa zbudowany pakiet, a następnie przebudowuje go poleceniem `--build` i wgrywa ponownie po każdej zmianie obserwowanej ścieżki, podmieniając Workera zainstalowanego wydania bez ponownego przyznawania uprawnień. Zobacz [Natywny interfejs](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/native.md).

Sekrety połączeń i wartości sekretów rozszerzeń są czytane ze standardowego wejścia, więc nigdy nie trafiają do argumentów procesu; z `--client-secret-stdin` i `--refresh-token-stdin` jednocześnie podaj sekret klienta w pierwszym wierszu. `connection authorize` wymaga sesji przeglądarki (`--session-file`) i zwraca adres autoryzacji u dostawcy, ale wywołanie zwrotne dostawcy kończy autoryzację tylko w sesji, która ją rozpoczęła, a Twoja przeglądarka jej nie ma; autoryzuj w aplikacji internetowej albo użyj `connection exchange-code` z kodem uzyskanym samodzielnie.

`webhook create` i `webhook rotate` wypisują punkt końcowy z jego `url` albo tylko ze ścieżką `path`, gdy wdrożenie nie ma ustawionego `EXTENSION_WEBHOOK_BASE_URL`. Adres jest pokazywany tylko ten jeden raz, więc od razu go zapisz. Zobacz [Webhooki](/pl/builders/extensions/#webhooki).

### Pakiety rozwiązań

```sh
acli solution-pack inspect --file pack.tar.zst
acli solution-pack plan create --file pack.tar.zst --prefix <prefix> --blueprint-publication draft|publish [--include-sample-data] [--map key=code ... --map-asset key=uuid ... --map-context key=code ...]
acli solution-pack plan get <plan-id>
acli solution-pack apply <plan-id>
acli solution-pack applications list [--limit <n>] [--cursor <next_cursor>]
acli solution-pack applications get | abandon <id>
acli solution-pack checks list <application-id> [--limit <n>] [--cursor <next_cursor>]
acli solution-pack checks rerun <application-id>
acli solution-pack checks get <application-id> <run-id>
acli presentation-asset list [--limit <n>] [--cursor <next_cursor>]
acli presentation-asset get <id>
acli presentation-asset download <id> --output <path>
```

### Logowanie jednokrotne

```sh
printf '%s' "$CLIENT_SECRET" | acli workspace identity-provider set --issuer <url> --client-id <id> --display-name <nazwa> --client-secret-stdin
acli workspace identity-provider get
acli workspace identity-provider update [--enabled true|false] [--password-sign-in all|owners]
acli workspace identity-provider delete
```

`acli operator workspace identity-provider <id> …` przyjmuje te same podpolecenia dla dowolnego obszaru roboczego. `acli workspace member unlink-identity <id-członka>` usuwa połączenie członka z dostawcą.

Przy logowaniu jednokrotnym zaloguj `acli` poleceniem `acli login`, które loguje się przez aplikację webową.

### Operator

Te polecenia obsługują całe wdrożenie, a nie jeden obszar roboczy. Token operatora odczytują z `ATTRICAT_OPERATOR_TOKEN` lub `--token-stdin` i nigdy nie wysyłają `ATTRICAT_TOKEN`.

```sh
acli operator workspace create --id <uuid> --name <nazwa> --login-identifier <identyfikator> --owner-email <email> [--owner-display-name <nazwa>]
acli operator workspace get <id>
acli operator workspace list [--limit <n>] [--cursor <next_cursor>]
acli operator workspace invite-owner <id> [--owner-email <email>] [--owner-display-name <nazwa>]
acli operator account erase <email>
```

Powtórz `create` z tymi samymi wartościami, aby dokończyć żądanie przerwane w połowie. `account erase` [usuwa konto osoby](/pl/operate/workspaces/#usuwanie-konta) ze wszystkich obszarów roboczych i nie można tego cofnąć. Wypisuje obszary robocze, których kontaktem rozliczeniowym był ten adres; ich rozliczenia trzeba wtedy uporządkować samodzielnie.

### Operacje

```sh
acli data-health summary | blueprints [--stale-after-days <n>]
acli data-health freshness | completeness | contexts | relationships | storage | background-processing
acli data-health refresh
acli metrics get --output metrics.prom
acli event dead-letters
acli event replay <consumer-id> <event-id>
```

`metrics get` uwierzytelnia się sekretem `api_metrics_token`, a nie osobistym tokenem API: przekaż go jako `ATTRICAT_TOKEN` lub przez `--token-stdin`. Polecenia `event` wymagają `roles.manage`.
