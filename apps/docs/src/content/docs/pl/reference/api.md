---
title: Dokumentacja API
description: Jak uwierzytelniać się w HTTP API Attricat, jakie obowiązują konwencje i jakie trasy są dostępne w poszczególnych obszarach.
---

Aplikacja webowa Attricat jest zbudowana na tym samym HTTP API, które możesz wywoływać ze skryptów i integracji. [CLI](/pl/reference/cli/) opakowuje niemal całe API.

## Bazowy adres URL

Trasy API są dostępne pod `/api`, np. `GET https://attricat.example.com/api/blueprints`; ścieżki na tej stronie są względne wobec tego prefiksu. Wszystkie pozostałe ścieżki należą do aplikacji webowej. Sondy stanu (`/health`, `/health/live`, `/health/ready`) i `/metrics` odpowiadają także w katalogu głównym, na potrzeby load balancerów, kontroli kontenerów i zbierania metryk.

## Uwierzytelnianie

**Osobisty token API**: wyślij `Authorization: Bearer cat_pat_…`. To token wyznacza obszar roboczy. Tokeny są zalecanym sposobem integracji.

**Sesja przeglądarki**: `POST /auth/login` ustawia plik cookie HttpOnly `attricat_session` oraz czytelny plik cookie `attricat_csrf`. Gdy logowanie wymaga kolejnego kroku, np. kodu logowania dwuetapowego lub wyboru obszaru roboczego, odpowiada zamiast tego `{"sign_in_step", "ticket", "expires_at"}`, a pliki cookie ustawia `POST /auth/login/two-step` lub `POST /auth/login/workspace` z tym biletem. Każde niebezpieczne żądanie (wszystko poza `GET`, `HEAD`, `OPTIONS`) wysłane z plikiem cookie musi także wysłać `X-Attricat-Csrf` z wartością pliku cookie CSRF.

Klienci nigdy nie wysyłają identyfikatora obszaru roboczego; zawsze pochodzi on z tokenu lub sesji.

Trasy publiczne, które nie wymagają danych uwierzytelniających: `/health`, `/health/live`, `/health/ready`, `POST /auth/discover`, `GET /auth/sample-logins`, `GET /client-config`, `POST /auth/login`, `POST /auth/login/two-step`, `POST /auth/login/workspace`, `POST /auth/password-reset`, `POST /auth/password-reset/inspect`, `POST /auth/password-reset/confirm`, `POST /onboarding/complete`, `POST /auth/oidc/start`, `POST /auth/oidc/invitation`, `GET /auth/oidc/callback/{workspace_id}`, `GET /public/extension-oauth/callback`, gdzie danymi uwierzytelniającymi jest jednorazowy stan OAuth, `GET /public/extension-files/{token}`, gdzie danymi uwierzytelniającymi jest token z linku, oraz `GET`/`POST /public/extension-webhooks/{token}`, gdzie danymi uwierzytelniającymi jest token w adresie URL, a nadawcę sprawdza rozszerzenie.

## Konwencje

- Żądania i odpowiedzi są w formacie JSON, chyba że trasa stanowi inaczej. Udane puste odpowiedzi mają kod `204`.
- Błędy zwracają status HTTP i treść w postaci `{"error": {"code": "record_schema_mismatch", "message": "…"}}`. Dopasowuj po `code`, a nie po komunikacie. Niektóre błędy dodają obiekt `error.details` z danymi, na podstawie których możesz działać, np. rekordem, który już ma dany klucz unikalny, lub kontrolami, które nie przeszły; zobacz niżej.
- `401` oznacza brak ważnych danych uwierzytelniających; `403` oznacza, że dane uwierzytelniające nie mają uprawnienia lub zakresu.
- `422` oznacza, że żądanie zostało zrozumiane, ale jest nieprawidłowe, np. schemat się nie kompiluje albo wartość nie spełnia swojego schematu walidacji.
- `409` oznacza konflikt z bieżącym stanem, np. przekroczenie limitu krotności relacji.
- Każda odpowiedź zawiera `x-request-id`. W tym nagłówku możesz wysłać własny UUID; pojawi się on w dzienniku audytu.
- Każda odpowiedź ma nagłówek `Server-Timing` z łącznym czasem po stronie serwera.

## Typowe kody błędów

| Kod | Status | Znaczenie |
| --- | --- | --- |
| `unauthenticated` | 401 | Żądanie nie ma prawidłowych danych uwierzytelniających. |
| `forbidden` | 403 | Dane uwierzytelniające nie mają uprawnienia lub zakresu. |
| `extension_not_allowed` | 403 | [Lista dozwolonych rozszerzeń](#ustawienia-obszaru-roboczego) obszaru roboczego nie obejmuje tego rozszerzenia. `details.extension_id` je wskazuje. |
| `agents_disabled` | 403 | Operator wdrożenia wyłączył agentów w obszarze roboczym. |
| `csrf_failed` | 403 | Niebezpieczne żądanie uwierzytelnione plikiem cookie nie ma nagłówka `X-Attricat-Csrf` albo ma w nim złą wartość. |
| `workspace_suspended` | 403 | Operator zawiesił obszar roboczy. Nikt nie może z niego korzystać, dopóki nie zostanie wznowiony; wylogowanie nadal działa. |
| `workspace_export_not_ready` | 409 | Eksport obszaru roboczego nie jest jeszcze gotowy, nie powiódł się albo minął czas na jego pobranie. `details.status` podaje jego stan. |
| `not_found` | 404 | Zasób nie istnieje lub nie jest dla Ciebie widoczny. |
| `payload_too_large` | 413 | Treść żądania przekracza limit. |
| `rate_limited` | 429 | Zbyt wiele prób logowania albo zbyt wiele żądań do jednego punktu końcowego webhooka. Spróbuj ponownie później. |
| `request_timeout` | 503 | Żądanie przekroczyło `HTTP_REQUEST_TIMEOUT_SECONDS`. Zapis mógł się mimo to wykonać, więc sprawdź to przed ponowieniem. |
| `invalid_input` | 422 | Treść żądania zawiera nieprawidłową wartość, na przykład powtórzony lub nieznany kod. Komunikat wskazuje, którą. Zapytanie `query` wyszukiwania, którego nie da się przetworzyć, zwraca ten kod ze statusem `400`. |
| `invalid_code` | 422 | Kod zawiera znaki inne niż litery ASCII, cyfry, łączniki i podkreślenia. |
| `code_taken` | 409 | Kod lub nazwa są już używane. `details.resource` to `blueprint`, `context`, `workflow`, `rule`, `team`, `reusable_attribute`, `reusable_attribute_group`, `connection` lub `webhook_endpoint`. |
| `default_context_protected` | 422 | Kontekstu domyślnego nie można zmienić ani usunąć. |
| `default_context_only` | 422 | Atrybut można zapisywać tylko w kontekście domyślnym. |
| `context_cycle` | 422 | Kontekst nie może stać się własnym potomkiem. |
| `context_in_use` | 422 | Nie można usunąć kontekstu, który ma potomków, wartości lub wykonania rozszerzeń. |
| `invalid_blueprint_definition` | 422 | YAML schematu się nie kompiluje. Komunikat podaje przyczynę. |
| `attribute_value_schema_mismatch` | 422 | Wartość nie spełnia `value_schema` swojego atrybutu. |
| `record_schema_mismatch` | 422 | Rekord nie spełnia swojego `record_schema` w którymś kontekście. |
| `relationship_cardinality_conflict` | 409 | Zapis relacji przekracza `cardinality` lub `target_cardinality` albo nadaje rekordowi w drzewie (`tree`) drugiego rodzica. |
| `relationship_target_type_mismatch` | 422 | Schemat powiązanego rekordu nie jest dozwolony przez `target_blueprint` ani `target_blueprints`. |
| `relationship_cycle` | 409 | Powiązanie zamknęłoby cykl w relacji `acyclic` lub `tree`. `details.path` wymienia identyfikatory rekordów wzdłuż cyklu. |
| `unique_key_conflict` | 409 | Inny rekord ma już te wartości klucza unikalnego. `details` zawiera `key`, `context`, `values` i `conflicting_record_id`. |
| `unique_key_duplicates` | 409 | Publikacja nowego klucza unikalnego lub przeniesienie kontekstu pod innego rodzica nie powiodły się, bo istniejące rekordy współdzieliłyby wartości. `details.duplicates` je wymienia. |
| `relationship_hierarchy_violations` | 409 | Publikacja `acyclic` lub `tree` nie powiodła się, bo istniejące powiązania zawierają cykle lub nadmiarowych rodziców. `details` je wymienia. |
| `generated_attribute_readonly` | 422 | Żądanie próbuje zapisać [atrybut generowany](/pl/reference/blueprint/#wartości-generowane), który przypisuje wyłącznie serwer. `details.attribute` go wskazuje. |
| `generated_reset_changed` | 409 | Wersja schematu zmienia `reset` atrybutu generowanego we wcześniejszej wersji, co powtórzyłoby numery. `details` zawiera `attribute`, `previous` i `requested`. |
| `generated_sequence_not_raised` | 409 | Podniesienie licznika podało `next_value` niższe od bieżącego. Liczniki można tylko podnosić. `details` zawiera `current` i `requested`. |
| `balance_attribute_readonly` | 422 | Żądanie próbuje zapisać [saldo](/pl/reference/blueprint/#atrybuty-sald), które zmieniają tylko przesunięcia. `details.attribute` je wskazuje. |
| `balance_below_minimum` | 409 | Przesunięcie obniżyłoby saldo poniżej `min`. `details` zawiera `attribute`, `record_id`, `available`, `requested` i `minimum` jako napisy dziesiętne oraz `reserved`, gdy saldo ma rezerwacje; `available` to wtedy wolna ilość. |
| `balance_record_not_empty` | 409 | Rekord nadal ma saldo i nie można go usunąć. `details` zawiera `attribute` i `balance`. |
| `movement_attribute_readonly` | 422 | Żądanie próbuje zapisać cel lub wynik, które serwer ustawia w rekordzie [przesunięcia](/pl/reference/blueprint/#jak-działa-przesunięcie). `details.attribute` go wskazuje. |
| `movement_target_mismatch` | 422 | Wartość klucza rekordu różni się od celu [wybranego](/pl/reference/blueprint/#wybór-celu) przez użytkownika. `details` zawiera `attribute` rekordu, `key_attribute` celu i `record_id` celu. |
| `movement_quantity_invalid` | 422 | Ilości przesunięcia brakuje albo nie jest większa od zera, a przesunięcie nie ma [`signed`](/pl/reference/blueprint/#ilości-ze-znakiem). `details.attribute` ją wskazuje. |
| `movement_factor_invalid` | 409 | Przelicznika powiązanego rekordu brakuje albo nie jest większy od zera. `details.attribute` go wskazuje. |
| `movement_target_missing` | 409 | Żaden rekord nie ma wartości klucza przesunięcia, a przesunięcie go nie tworzy. `details` zawiera `blueprint` i `key`. |
| `movement_immutable` | 409 | Wartość odczytana lub ustawiona przez przesunięcie rekordu nie może się zmienić. Zamiast tego wycofaj rekord. `details.attribute` ją wskazuje. |
| `movement_target_key_immutable` | 409 | Atrybut należy do klucza unikalnego, po którym przesunięcia odnajdują ten rekord, np. produkt pozycji magazynowej, i nie może się zmienić. `details.attribute` go wskazuje. |
| `referenced_value_locked` | 409 | Atrybut deklaruje [`lock_when_referenced`](/pl/reference/blueprint/#klucze-wspólne), a inny rekord wskazuje na ten rekord, więc wartości nie można zmienić. `details.attribute` go wskazuje. |
| `owned_records_readonly` | 422 | Żądanie próbuje zapisać atrybut [`owned_records`](/pl/reference/blueprint/#rekordy-składowe), który wymienia rekordy składowe tego rekordu i nie przechowuje wartości. `details.attribute` go wskazuje. Zmień zamiast tego te rekordy. |
| `owned_record_moved` | 409 | Rekord jest częścią innego rekordu i jego relacji zwrotnej nie można zmienić na inny rekord. `details.attribute` wskazuje relację zwrotną. |
| `owned_records_exceeded` | 422 | Rekord ma więcej rekordów składowych, niż zwraca `include=owned_records`. `details.max_records` podaje limit. |
| `duplicate_disabled` | 422 | Rewizja schematu rekordu nie deklaruje [`duplicate`](/pl/reference/blueprint/#duplikaty), więc jego rekordów nie można duplikować. `details.blueprint_code` go wskazuje. |
| `duplicate_needs_unique_values` | 422 | Kopia rekordu lub jednego z jego rekordów składowych nie miałaby wartości unikalnej wymaganej przez schemat rekordu. `details` zawiera `blueprint_code` i `attributes`. Podaj wartości rekordu w `values` duplikatu; dla rekordu składowego utwórz zamiast tego nowy rekord. |
| `duplicate_value_not_accepted` | 422 | `values` duplikatu wskazują atrybut, którego wartość kopia zachowuje. Można podać tylko atrybuty kluczy unikalnych, których kopia nie dostaje. `details.attribute_code` go wskazuje. |
| `duplicate_owned_records_forbidden` | 403 | Nie masz dostępu do niektórych rekordów składowych, które duplikat by skopiował. `details.blueprint_codes` wskazuje ich schematy. Nic nie jest kopiowane. |
| `duplicate_owned_movements_applied` | 409 | Kopia rekordu składowego zaksięgowałaby przesunięcie albo trafiłaby niezaksięgowana do kopii zamówienia, która pozostaje zaksięgowana. `details.blueprint_codes` wskazuje ich schematy. Nic nie jest kopiowane. Ustaw status przez `duplicate.values`. |
| `duplicate_owned_records_exceeded` | 422 | Rekord ma więcej rekordów składowych, niż kopiuje jeden duplikat. `details` zawiera `max_records` i `max_depth`. |
| `movement_record_undeletable` | 409 | Rekordów przesunięć nie można usuwać. Zamiast tego wycofaj rekord. |
| `movement_already_reversed` | 409 | Rekord jest już wycofany. `details` zawiera `record_id` i `reversed_by`. |
| `movement_reversal_of_reversal` | 409 | Rekord wycofuje inny rekord i sam nie może zostać wycofany. `details.record_id` go wskazuje. |
| `movement_not_applied` | 409 | Żadne przesunięcie rekordu nie zostało jeszcze zaksięgowane, więc nie ma czego wycofać. `details.record_id` go wskazuje. |
| `movement_lines_locked` | 409 | Przesunięcia pozycji zlecenia są zaksięgowane, więc nie można dodawać, przenosić ani usuwać jego pozycji. `details.order_id` wskazuje zlecenie. |
| `movement_lines_exceeded` | 422 | Zmiana statusu zaksięgowałaby przesunięcia większej liczby pozycji, niż pozwala `details.limit`. |
| `movement_reversal_mismatch` | 422 | Wartość przesłana w wycofaniu różni się od wycofywanego rekordu. `details.attribute` ją wskazuje. |
| `stale_record` | 409 | `expected_updated_at` nie odpowiada już rekordowi. Wczytaj go ponownie i spróbuj jeszcze raz. |
| `stale_rule` | 409 | `expected_version` nie odpowiada już regule. `details.version` wskazuje jej bieżącą rewizję. |
| `status_precondition_required` | 428 | Zapis atrybutu statusu nie zawiera `expected_updated_at`. Odczytaj rekord i wyślij jego `updated_at`. |
| `status_transition_forbidden` | 403 | Przejście statusu wymaga uprawnienia lub roli, których wywołujący nie ma. |
| `status_separation_of_duties` | 403 | Przejście statusu musi wykonać ktoś inny niż osoba, która wykonała wcześniejsze przejście. Nie dotyczy osób z uprawnieniem `records.unlock`. |
| `record_locked` | 409 | Status rekordu blokuje zmienianą treść albo rekordu nie można usunąć, dopóki jest zablokowany. |
| `status_not_locked` | 409 | Odblokowanie wskazało status, który nie blokuje rekordu. |
| `record_id_taken` | 409 | Operacja `create` we wsadzie wybrała `record_id`, który już istnieje. |
| `invalid_search_cursor` | 400 | `page.cursor` jest nieprawidłowy albo należy do innego sortowania lub zakresu wyników. Wyszukaj ponownie od pierwszej strony. |
| `invalid_search_sort` | 422 | Wyszukiwania nie można tak posortować, np. według kolumny lub kanału publikacji, które już nie istnieją. Usuń sortowanie i wyszukaj ponownie. |
| `relationship_path_sort_requires_single_result_version` | 422 | Sortowanie według powiązanej wartości w kilku wersjach schematu. |
| `relationship_path_type_conflict` | 422 | Ścieżka relacji przechodzi przez relację do kilku schematów, które deklarują jej następny atrybut z różnymi typami wartości lub relację do różnych schematów. `details.conflicts` wymienia schematy każdego rodzaju. |
| `file_processing` | 409 | Plik nie jest jeszcze gotowy do pobrania. |
| `file_scan_pending` | 409 | Plik jest jeszcze sprawdzany pod kątem złośliwego oprogramowania; nie można go jeszcze pobrać ani dołączyć. Wskazuje go `details.file_id`. |
| `file_infected` | 422 | Skanowanie antywirusowe odrzuciło plik; nigdy nie jest udostępniany. Wskazuje go `details.file_id`. |
| `approval_already_decided` | 409 | Wywołanie narzędzia przez agenta zostało już zatwierdzone lub odrzucone. |
| `service_unavailable` | 503 | Serwer osiągnął limit równoczesnych żądań, zapis był w konflikcie z innym i można go ponowić albo usługa potrzebna trasie nie jest skonfigurowana, na przykład dostawca AI dla tras agentów. |
| `record_check_failed` | 422 | Kontrola z `x-attricat-checks` nie przechodzi w którymś kontekście. |
| `transition_conditions_unmet` | 422 | Warunki przejścia statusu nie są spełnione. |
| `rule_violation` | 422 | Po zapisie rekord naruszałby egzekwowaną regułę. |
| `publication_checks_failed` | 422 | Kontrole wymagane przez kanał nie przechodzą. `details.context` to kod kanału. |
| `invalid_rule_definition` | 422 | YAML reguły jest nieprawidłowy lub nie pasuje do najnowszej opublikowanej rewizji jej schematu. |
| `blueprint_not_published` | 422 | Schemat nie ma jeszcze opublikowanej rewizji, na przykład przy tworzeniu dla niego reguły. |
| `blueprint_archived` | 409 | Schemat jest zarchiwizowany: nie przyjmuje nowych rekordów, a nowa rewizja nie może się z nim łączyć ani być właścicielem jego rekordów. `details.blueprint` to jego kod. Najpierw go przywróć. |
| `blueprint_in_use` | 409 | Schematu nie można zarchiwizować, dopóki opublikowane schematy łączą się z nim lub są właścicielami jego rekordów. `details.blueprints` zawiera ich kody. |
| `rule_revision_unchanged` | 409 | Zapisywana definicja jest identyczna z bieżącą rewizją reguły, więc nic nie zapisano. `details.version` wskazuje tę rewizję. Definicję wcześniejszej rewizji można zapisać ponownie. |
| `rule_not_enabled` | 422 | Zwykłe ręczne wykonanie wymaga włączonej reguły. Najpierw włącz regułę albo uruchom próbne wykonanie. |
| `workflow_not_enabled` | 422 | Ręczne wykonanie przepływu pracy wymaga włączonej wersji. Najpierw włącz przepływ pracy. |
| `rule_dry_run_required` | 409 | Włączenie egzekwowanej reguły albo zapisanie egzekwowanej zmiany we włączonej regule wymaga najpierw ukończonego pełnego próbnego wykonania tej definicji. Jeśli ostatnie próbne wykonanie zatrzymało się na limicie rekordów, `details` ma postać `{"truncated": true, "existing_violations": …}`. |
| `rule_has_existing_violations` | 409 | Próbne wykonanie znalazło naruszenia. `details.existing_violations` podaje ich liczbę. |

### Szczegóły błędu

`record_check_failed`, `transition_conditions_unmet`, `rule_violation` i `publication_checks_failed` wymieniają do 50 naruszeń w `error.details.violations`:

```json
{"error": {"code": "transition_conditions_unmet", "message": "…", "details": {"violations": [
  {"source": "transition_condition", "code": "approver-set", "message": "Set an approver before release",
   "contexts": ["default"], "attributes": ["approved_by"],
   "transition": {"attribute_code": "status", "from": "review", "to": "released"},
   "evidence": {"attribute_code": "approved_by"}}
]}}}
```

| Pole | Opis |
| --- | --- |
| `source` | `record_check`, `transition_condition`, `rule` lub, tylko przy publikacji, `record_schema`. |
| `code` | Kod kontroli, warunku lub reguły. |
| `message` | Własny komunikat sprawdzenia lub warunku, nazwa reguły albo komunikat wygenerowany. |
| `contexts` | Kody kontekstów, w których wystąpił problem. |
| `attributes` | Atrybuty tego rekordu, których dotyczy naruszenie, np. obie strony porównania lub relacja kontroli `linked`. Służą do wyróżnienia pól. |
| `severity` | Dla reguł: waga reguły. |
| `transition` | Dla warunków i chronionych przejść: `attribute_code`, `from` i `to`. |
| `evidence` | Szczegóły, np. porównywane wartości lub identyfikatory powiązanych rekordów, które nie przeszły kontroli. Niepowodzenia publikacji zbiorczej dodają `record_id`. |

`publication_checks_failed` ma też `details.context`, czyli kod kanału. Znaczenie każdego błędu i sposób naprawy opisuje [Walidacja](/pl/builders/validation/#błędy-i-ich-naprawa).

## Trasy

[Opis operacji](/reference/api-operations/) (po angielsku) wymienia każdą trasę wraz z parametrami, treścią żądania i odpowiedziami; jest generowany z samego API. Poniższe tabele grupują trasy według obszaru i wyjaśniają, do czego służą.

### Schematy

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET` | `/blueprints` | Opublikowane schematy rekordów, bez [zarchiwizowanych](/pl/builders/revisions/#archiwizuj-schemat). Dodaj `include_drafts=true`, aby uwzględnić wersje robocze, oraz `include_archived=true`, aby uwzględnić zarchiwizowane schematy. Każdy ma `archived_at`, równe `null`, jeśli schemat nie jest zarchiwizowany. |
| `GET` | `/blueprints/catalogue` | Wszystkie rodziny schematów i wersje, łącznie z zarchiwizowanymi, każda z `archived_at`. |
| `POST` | `/blueprints` | Tworzy schemat (pierwszy szkic) z `{"definition": "<yaml>"}`. |
| `GET`, `POST` | `/blueprints/{id}/versions` | Wyświetla wersje lub tworzy kolejny szkic. |
| `POST` | `/blueprints/validate`, `/blueprints/{id}/versions/validate` | Uruchamia wszystkie kontrole, które wykonałoby utworzenie schematu lub jego kolejnego szkicu, niczego nie zapisując. Zwraca powstały schemat i atrybuty albo ten sam błąd, który zwróciłby zapis. |
| `GET` | `/blueprints/{id}` | Bieżąca opublikowana wersja. |
| `GET` | `/blueprints/{id}/versions/{version}` | Konkretna wersja, w tym szkice. |
| `POST` | `/blueprints/{id}/archive`, `/blueprints/{id}/restore` | Archiwizuje schemat rekordów lub go przywraca (`blueprints.publish`). Zwraca schemat z `archived_at`. Archiwizacja kończy się błędem `blueprint_in_use`, dopóki opublikowane schematy łączą się z nim lub są właścicielami jego rekordów. |
| `POST` | `/blueprints/{id}/versions/{version}/publish` | Publikuje szkic. Reguły nigdy tego nie blokują. Jeśli włączone [reguły](/pl/builders/rules/#reguły-i-rewizje-schematu) nie pasują do nowej rewizji, odpowiedź zawiera `rule_warnings`: `[{rule_id, code, name, reason, message}]`, gdzie `reason` to `attribute_missing`, `attribute_type_changed` lub `status_changed`. Zawiera też `reference_warnings`: `[{blueprint_id, blueprint_code, blueprint_name, attribute_code, setting, message}]`, czyli relacje, do których [`picker_filter`](/pl/reference/blueprint/#filtr-wyboru) lub [`target_scope`](/pl/reference/blueprint/#zakres-celu) (`setting`) nowa rewizja już nie pasuje. |
| `GET` | `/blueprints/by-code/{code}` i `/blueprints/by-code/{code}/versions/{version}` | Wyszukiwanie po kodzie. Schemat, którego rekordy są [częścią rekordów innego schematu](/pl/reference/blueprint/#rekordy-składowe), ma `owner`: `{blueprint, attribute, back_link}`, czyli opublikowanego właściciela, jego atrybut `owned_records` i relację zwrotną. |
| `GET` | `/blueprints/{id}/migration-batches` | Partie migracji w tle. |
| `GET` | `/blueprints/{id}/versions/{version}/safe-migration-impact` | Skutki migracji zgodnych rekordów do tej wersji: `eligible_records`, `removed_attribute_codes`, `records_with_removed_values`, `removed_values`, `requires_removal_disposition` oraz `blockers`: `[{kind, attribute_code}]`, czyli zmiany, które uniemożliwiają automatyczną migrację rekordów; pusta lista oznacza, że jest możliwa. `kind` to `record_schema_narrowed`, `value_type_changed`, `value_schema_narrowed`, `file_policy_narrowed`, `relationship_targets_narrowed`, `cardinality_narrowed`, `target_cardinality_narrowed`, `context_editable_narrowed`, `generated_changed`, `hierarchy_changed`, `balance_changed` lub `extension_type_changed`; dla schematu rekordu `attribute_code` ma wartość `null`. |
| `POST` | `/blueprints/{id}/versions/{version}/safe-migration-batches` | Rozpoczyna partię w tle, która migruje zgodne rekordy do tej wersji (`blueprints.publish`). Dopóki skutki migracji wymieniają `blockers`, żądanie kończy się błędem `409 blueprint_migration_not_safe`. Jeśli wersja usuwa atrybuty, które mają wartości, wyślij `{"removal_disposition": "archive"}`. Zwraca `202`. |
| `GET` | `/blueprints/{id}/sequences` | Liczniki [atrybutów generowanych](/pl/reference/blueprint/#liczniki) schematu z `attribute_code`, `period`, `next_value` i `updated_at`. |
| `POST` | `/blueprints/{id}/sequences/{attribute_code}/advance` | Podnosi licznik: `{"next_value": 10000, "period": "2026"}`. `period` domyślnie oznacza bieżący okres. Wymaga `blueprints.publish`. |
| `GET` | `/blueprints/{id}/connector-jobs` | Zadania konektorów. |
| `POST` | `/blueprint-connector-jobs/{id}/run` | Uruchamia zadanie konektora z `{"idempotency_key": "…"}`. |
| `POST` | `/blueprint-connector-jobs/{id}/resync` | Ponownie eksportuje każdy opublikowany rekord zadania eksportu: `{"idempotency_key": "…"}` oraz `record_ids` (tylko te rekordy) albo `status` (tylko rekordy z tym stanem eksportu w połączeniu zadania; ponad 10 000 takich rekordów daje błąd `422`, więc wtedy wykonaj ponowny eksport całego zadania). Zwraca `{"run_ids": [...]}`. |
| `GET`, `POST` | `/reusable-attributes`; `POST /reusable-attributes/{id}/versions`; `POST /reusable-attribute-revisions/{id}/publish`; `GET`, `POST /reusable-attribute-groups`; `PATCH`, `DELETE /reusable-attribute-groups/{id}` | Atrybuty wielokrotnego użytku. Grupa podaje swoich członków w `reusable_attribute_codes` (`namespace:code`), a jej własnego `code` nie można zmienić. Zastosowanie grupy dołącza najnowszą opublikowaną rewizję każdego członka. Edycja lub usunięcie grupy nie zmienia rekordów. |
| `POST` | `/reusable-attributes/validate`, `/reusable-attributes/{id}/versions/validate` | Uruchamia wszystkie kontrole, które wykonałoby utworzenie atrybutu wielokrotnego użytku lub jego kolejnej wersji, niczego nie zapisując. |

### Rekordy

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `POST` | `/v1/records` | Tworzy rekord z wartościami, opcjonalnymi przesłanymi plikami (`files`) oraz opcjonalnymi `system_tags` i `system_metadata`. Zobacz [Pliki nowego rekordu](#pliki-nowego-rekordu). |
| `POST` | `/v1/records/batch` | Tworzy, aktualizuje i usuwa kilka rekordów naraz: zapisują się wszystkie zmiany albo żadna. Zobacz [Zmiany wsadowe](#zmiany-wsadowe). |
| `GET`, `PUT` | `/v1/records/{id}` | Odczytuje lub aktualizuje formularz rekordu: wartości, relacje, usunięcia, adnotacje. `?include=owned_records` opisuje sekcja [Rekordy składowe w odczycie rekordu](#rekordy-składowe-w-odczycie-rekordu). |
| `GET`, `DELETE` | `/records/{id}` | Odczytuje lub usuwa rekord. Usunięcie rekordu usuwa też jego [rekordy składowe](/pl/reference/blueprint/#rekordy-składowe), a gdy któregoś z nich nie można usunąć, nic nie zostaje usunięte. |
| `POST` | `/v1/records/{id}/duplicate` | Tworzy kopię rekordu z jego wartościami, relacjami i plikami, gdy jego schemat deklaruje [`duplicate`](/pl/reference/blueprint/#duplikaty); jego `values` zastępują wartości oryginału. Wartości kluczy unikalnych, wartości generowane, salda i wartości ustawiane przez przesunięcie nie są kopiowane. Opcjonalna treść `{"values": [...]}`, w kształcie jak przy tworzeniu, nadaje kopii nowe wartości atrybutów kluczy unikalnych w kontekście domyślnym i musi zawierać te, których wymaga schemat rekordu; są sprawdzane jak wartości każdego nowego rekordu; kopia rekordu przesunięcia stosuje własne przesunięcie. Kopiowane są też [rekordy składowe](/pl/reference/blueprint/#rekordy-składowe), najwyżej 4 poziomy; `owned_records` podaje ich liczbę dla każdego schematu (`blueprint_code`, `blueprint_name`, `count`). |
| `GET` | `/v1/records/{id}/duplicate/preview` | `{"owned_records": [...], "required_values": [...]}`: rekordy składowe, do których masz dostęp i które duplikat by skopiował, w tym samym kształcie, oraz kody wymaganych atrybutów kluczy unikalnych, które trzeba podać w duplikacie. Niczego nie zapisuje. |
| `POST` | `/v1/records/search` | Wyszukiwanie. Zobacz poniżej. |
| `POST` | `/v1/records/export?separator=…` | Wszystkie rekordy znalezione przez wyszukiwanie, jako CSV, który można zaimportować z powrotem. Zobacz [Import i eksport CSV](#import-i-eksport-csv). |
| `GET`, `POST` | `/v1/record-imports` | Twoje ostatnie importy (`?blueprint=…`) albo przesłanie pliku CSV (`?blueprint=…&file_name=…`, plik jako treść żądania). |
| `GET` | `/v1/record-imports/{id}` | Jeden z Twoich importów, z postępem i problemami. |
| `POST` | `/v1/record-imports/{id}/preview`, `/start`, `/cancel` | Sprawdzenie każdego wiersza z przypisaniem kolumn, import sprawdzonych wierszy albo zatrzymanie. |
| `GET` | `/v1/record-import-options?blueprint=…` | Atrybuty, konteksty i klucze unikalne, których może użyć przypisanie kolumn. |
| `POST` | `/v1/records/labels` | Etykiety wyświetlane dla maksymalnie 100 identyfikatorów rekordów: `{"record_ids": [...]}`. Zwraca tylko istniejące rekordy, które możesz odczytać; pozostałe identyfikatory są pomijane. |
| `POST` | `/v1/records/facets/relationship-tree/children` | Jedna strona elementów podrzędnych fasety relacji, z liczebnościami. |
| `GET` | `/v1/records/reusable-attributes?blueprint=…` | Atrybuty wielokrotnego użytku, które **Przeglądarka rekordów** oferuje jako filtry schematu: dołączone do rekordów jego bieżącej wersji, których wersja atrybutu ustawia `searchable` i `facetable`. |
| `POST` | `/v1/records/facets/system-tags` | Tagi systemowe rekordów danego schematu, z liczebnościami. Zobacz [Faseta tagów systemowych](#faseta-tagów-systemowych). |
| `GET` | `/records/{id}/preview` | Wartości w poszczególnych kontekstach, z powiązanymi rekordami osadzonymi w odpowiedzi. |
| `GET` | `/records/{id}/resolved-preview?context_id=…` | Wartości rozstrzygnięte w jednym kontekście, wraz z kontekstem, z którego pochodzi każda z nich, oraz w `suffix_values` wartości ścieżek [`suffix`](/pl/builders/views/#jednostki-po-liczbach) układu według ścieżki. |
| `GET` | `/records/{id}/hierarchy` | Przodkowie wzdłuż relacji. |
| `GET` | `/records/{id}/events` | Zdarzenia wysyłane przez serwer, dopóki rekord jest otwarty: `record.changed` z `{"record_id", "updated_at"}` przy otwarciu strumienia i po każdej zmianie rekordu, niezależnie od tego, kto go zmienił, oraz `record.deleted` przed zakończeniem strumienia. Aby zobaczyć, co się zmieniło, odczytaj rekord ponownie. Zdarzenie `error` kończy strumień, gdy utracisz dostęp; strumień zamyka się też po 15 minutach lub przy wyłączaniu serwera, a ponowne połączenie zaczyna się od bieżącej wersji. `503`, gdy masz już otwartych zbyt wiele. |
| `POST` | `/v1/records/{id}/incoming-relationships` | Rekordy wskazujące na ten rekord. |
| `GET` | `/records` | Przeglądanie celów relacji. |
| `GET` | `/records/{id}/values/current` | Bieżące wartości bezpośrednie i powiązania. |
| `POST` | `/records/{id}/values` | Dołącza wartości. |
| `POST` | `/records/{id}/relationships/replace`, `/remove` | Zastępuje lub usuwa cele relacji. |
| `GET` | `/records/{id}/changes` | Historia zmian. Dodaj `limit` (od 1 do 50) i `offset`, aby stronicować. Historia nie utrzymuje pliku: `deleted_file_ids` zmiany wskazuje wspomniane w niej pliki, które nie są już przechowywane. |
| `GET` | `/records/{id}/values/history` | Historia wartości. Stronicowanie jak wyżej. |
| `POST` | `/records/{id}/values/history/{history_id}/restore` | Przywraca wcześniejszą wartość. |
| `GET` | `/v1/records/{id}/movements` | Przesunięcia, które zmieniły [salda](/pl/reference/blueprint/#atrybuty-sald) rekordu, np. przyjęcia i wydania stanu magazynowego, w kolejności, w jakiej je zmieniały: `{items, next_after}`. Każda pozycja ma `sequence` (od 1, bez luk), `record_id`, `record_blueprint`, `movement_code`, `balance`, `amount` (liczba dziesiętna jako tekst), `direction` (`in` lub `out`) i `applied_at`. Podaj `after` (numer kolejny) i `limit` (1–500, domyślnie 100); na ostatniej stronie nie ma `next_after`. Odtworzenie pozycji po kolei odbudowuje każde saldo rekordu. `record_id`, `record_blueprint` i `movement_code` mają wartość `null` dla rekordu, którego nie możesz odczytać. |
| `POST` | `/v1/records/{id}/blueprint-migration/preview` | Sprawdza migrację do bieżącej wersji. Problem dotyczący zapisanej wartości zawiera jej `context_id`. |
| `POST` | `/v1/records/{id}/blueprint-migration` | Migruje. `discard_attributes` archiwizuje atrybut we wszystkich kontekstach; `remove_values` (`attribute_code`, `context_id`) archiwizuje go w jednym; `files` przypisuje przesłane wstępnie pliki, więc można dostarczyć nowo wymagany plik. |
| `POST` | `/v1/records/{id}/reusable-attributes`, `/v1/records/{id}/reusable-attribute-groups/{group_id}` | Dołącza atrybut lub grupę atrybutów wielokrotnego użytku. |
| `GET` | `/v1/records/{id}/status-transitions?context_id=…` | Zadeklarowane przejścia z zapisanego statusu w jednym kontekście (bez parametru: kontekst domyślny): `{"items": [{attribute_code, from, to, code, allowed, denial_code, denial_reason, waives_separation, unmet}]}`. `denial_code` to `status_transition_forbidden`, `status_separation_of_duties` lub `transition_conditions_unmet`; `waives_separation` ma wartość `true`, gdy przejście jest dozwolone tylko dzięki uprawnieniu `records.unlock`; `unmet` wymienia niespełnione warunki i egzekwowane reguły jako naruszenia. |
| `POST` | `/v1/records/{id}/status-unlock` | Zmiana statusu blokującego na dowolną z jego opcji, poza przejściami schematu: `{"attribute_code": "…", "context_id": "…", "to": "…", "expected_updated_at": "…"}`; `context_id` jest opcjonalny (kontekst domyślny). Zmienia się tylko status. Wymaga `records.unlock` (właściciele i administratorzy). Zwraca rekord. |
| `GET` | `/v1/records/{id}/approvals` | Zatwierdzenia zarejestrowane przez przejścia statusów, od najnowszych, po 20 na stronę, z osobą zatwierdzającą, czasem, skrótem objętej treści i powodem unieważnienia. Zwraca `{"items","has_more"}`; kontynuuj z `before_time` (`approved_at` ostatniego elementu) i `before_id`. |
| `GET` | `/v1/records/{id}/export-status` | Stan eksportu rekordu we wszystkich rozszerzeniach eksportujących (`statuses`: połączenie, status, zewnętrzny identyfikator, błąd, ostatnia synchronizacja) oraz włączone miejsca docelowe eksportu (`destinations`). |
| `GET` | `/v1/records/{id}/retention-holds` | Blokady retencji na plikach rekordu, od najnowszych, po 20 na stronę. Zwraca `{"items","has_more"}`; kontynuuj z `before_time` (`created_at` ostatniego elementu) i `before_id`. |
| `GET`, `POST` | `/v1/records/{id}/comments` | Komentarze rekordu, od najnowszych, po 30 na stronę, z `has_more`; kontynuuj z `before_time` i `before_id`. Wysłanie `{"body": "…"}` (Markdown, do 10 000 znaków) dodaje komentarz i zwraca `204`. Komentować może każdy, kto może odczytać rekord. |
| `GET` | `/v1/records/{id}/comments/count` | `{"count"}`. |
| `PATCH` | `/v1/records/{id}/comments/{comment_id}` | Edytuje własny komentarz: `{"body", "revision"}` z odczytaną wartością `revision`. Zwraca `204` albo `409` `comment_conflict`, jeśli komentarz od tego czasu się zmienił. |
| `DELETE` | `/v1/records/{id}/comments/{comment_id}?revision=<n>` | Usuwa własny komentarz z odczytaną wartością `revision`. Zwraca `204` albo `409` `comment_conflict`, jeśli komentarz od tego czasu się zmienił. |

#### Rekordy składowe w odczycie rekordu

`GET /v1/records/{id}?include=owned_records` dodaje do formularza rekordu `owned_records`: obiekt, którego kluczami są kody atrybutów [`owned_records`](/pl/reference/blueprint/#rekordy-składowe), a wartościami listy `{record, owned_records}` w kolejności utworzenia. Własne `owned_records` rekordu zagnieżdża w ten sam sposób jego rekordy składowe, najwyżej 4 poziomy, i jest pomijane, gdy rekord nie ma rekordów składowych.

```json
{ "owned_records": { "lines": [
  { "record": { "id": "…", "blueprint_id": "…" } }
] } }
```

Wymieniane są tylko rekordy, które możesz odczytać. Ponad 2000 rekordów składowych zwraca `422 owned_records_exceeded`, a każda inna wartość `include` – `422 invalid_input`. Bez `include` odpowiedź nie zawiera `owned_records`.

### Zmiany wsadowe

Niektóre zmiany mają sens tylko razem: wydanie nowej wersji dokumentu i oznaczenie poprzedniej jako zastąpionej albo zarejestrowanie przemieszczenia i aktualizacja bieżącej lokalizacji obiektu. Wyślij je jako jeden wsad, aby błąd nie zostawił zapisanej tylko połowy zmiany.

```json
POST /api/v1/records/batch
{
  "operations": [
    {
      "op": "create",
      "record_id": "5b0b8c55-0c55-4cc5-9a0f-4a4c3d1a2b10",
      "blueprint": { "code": "document_revision" },
      "values": [
        { "kind": "scalar", "attribute_code": "label", "context_id": null, "value": "B" },
        { "kind": "scalar", "attribute_code": "status", "context_id": null, "value": "released" },
        { "kind": "relationship", "attribute_code": "previous", "context_id": null,
          "target_record_id": "1f7e2d9a-6a3e-4a8a-9d0c-2f8d4f7f9e11" }
      ]
    },
    {
      "op": "update",
      "record_id": "1f7e2d9a-6a3e-4a8a-9d0c-2f8d4f7f9e11",
      "expected_updated_at": "2026-10-01T09:30:00Z",
      "values": [
        { "kind": "scalar", "attribute_code": "status", "context_id": null, "value": "superseded" }
      ]
    }
  ]
}
```

- `op` to `create`, `update` lub `delete`. `create` przyjmuje te same pola co `POST /v1/records` oraz opcjonalny wybrany przez Ciebie `record_id`, aby kolejne operacje mogły powiązać się z nowym rekordem. `update` przyjmuje te same pola co `PUT /v1/records/{id}`. `delete` przyjmuje `record_id`.
- `expected_updated_at` w `update` i `delete` jest warunkiem wstępnym: jeśli rekord zmienił się od odczytu, wsad kończy się błędem `409 stale_record`. Zmiany statusu go wymagają, tak jak pojedyncza aktualizacja.
- Operacje są wykonywane po kolei, a każda jest sprawdzana jak odpowiednie pojedyncze żądanie w chwili wykonania: wartości, schematy walidacji, przejścia statusów, reguły relacji i klucze unikalne. Ułóż je tak, aby każda była poprawna w swojej kolejności.
- Wsad ma od 1 do 50 operacji i do 1000 wartości, powiązań i usunięć. Rekord może wystąpić tylko w jednej operacji.
- Każda operacja wymaga własnego uprawnienia: `records.write` dla rekordu, aby go zaktualizować, `records.delete`, aby go usunąć, oraz `records.write` w całym obszarze roboczym, aby utworzyć rekord. Jeśli któregoś brakuje, nic nie jest wykonywane, a odpowiedź to `403`.

Udany wsad zwraca `200` z jednym wynikiem na operację, np. `{"op": "update", "record": {…}}` lub `{"op": "delete", "record_id": "…"}`. Każda operacja jest zapisywana w dzienniku audytu i emituje swoje zwykłe zdarzenie, ale dopiero po zapisaniu całego wsadu.

Jeśli operacja się nie powiedzie, nic nie zostaje zapisane. Odpowiedź ma status i kod błędu tej operacji, komunikat zaczyna się od `operation <index>:`, a `error.details` zawiera `operation_index` i `record_id`. Popraw tę operację i wyślij cały wsad ponownie. Odpowiednikiem w CLI jest `acli record batch --operations <file>`.

### Wyszukiwanie

```json
POST /api/v1/records/search
{
  "blueprint": { "code": "product", "version": 3 },
  "query": "colors.name:red linen",
  "filters": [{ "field": "price", "operator": "lt", "value": 50 }],
  "relationship_tree_facets": [{
    "source_relationship_field": "categories",
    "hierarchy_field": "parent",
    "context_id": "00000000-0000-4000-8000-000000000001",
    "selected_target_ids": ["e8b7a8d3-c954-4c0f-b658-0f686ba466a3"]
  }],
  "system_tags": ["needs-review"],
  "export_status": { "extension_id": "acme.shopify", "connection": "shop-eu", "status": "rejected" },
  "data_quality": "open",
  "context_code": "PL",
  "sort": { "field": "title", "direction": "asc" },
  "page": { "size": 50, "cursor": null }
}
```

- Pomiń `blueprint.version`, aby przeszukać wszystkie opublikowane wersje.
- `query` używa [składni wyszukiwania](/pl/guides/search-syntax/).
- `source_relationship_field` może być ścieżką relacji o maksymalnie trzech krokach, na przykład `model.brand`. Każdy krok musi mieć jeden schemat docelowy i `cardinality: one` i jest rozstrzygany w kontekście fasety z własnym dziedziczeniem kontekstu. Punkt końcowy elementów podrzędnych przyjmuje te same ścieżki.
- Element `relationship_tree_facets` bez `source_relationship_field` filtruje przeszukiwany schemat według jego własnego `hierarchy_field`: rekord pasuje, gdy jest wybranym węzłem lub jednym z jego potomków. Punkt końcowy elementów podrzędnych przyjmuje to samo pominięcie, aby wyświetlić własne drzewo schematu, licząc każdy węzeł wraz ze wszystkim, co znajduje się pod nim.
- `export_status` zostawia rekordy z danym stanem eksportu w połączeniu jednego rozszerzenia albo w jego domyślnym miejscu docelowym, gdy pominięto `connection`. `status` to `pending`, `synced`, `rejected`, `retrying`, `uncertain` lub `withdrawn`. Łączy się z pozostałymi filtrami jak każdy z nich i nie ma limitu liczby rekordów w danym stanie.
- `data_quality` zostawia rekordy według ich nierozwiązanych ustaleń reguł: `open` (co najmniej jedno otwarte ustalenie), `acknowledged` (nierozwiązane ustalenia, wszystkie potwierdzone) lub `clean` (brak). Wymaga `rules.read`; bez niego żądanie zwraca `403 data_quality_filter_forbidden`.
- Operatory filtrów to `eq`, `contains`, `starts_with`, `gt`, `gte`, `lt`, `lte` i `is_set`, którego `value` to `true` lub `false`. `field` może być ścieżką relacji o maksymalnie trzech krokach.
- `relationship_filters` (`[{"field", "selected_target_ids"}]`) zachowuje rekordy, które przez `field`, ścieżkę relacji o maksymalnie trzech krokach, docierają do wybranych celów. `field` może też być kodem atrybutu [`owned_records`](/pl/reference/blueprint/#rekordy-składowe), np. `lines`: rekord pasuje wtedy, gdy jeden z jego rekordów składowych wskazuje wybrany rekord dowolną relacją poza relacją zwrotną do właściciela. Z `"match": "all"` każdy wybrany rekord może być na innym rekordzie składowym.
- Ścieżka filtra, sortowania lub `relationship_filters` może przechodzić przez relację do kilku schematów. Następny segment jest wyszukiwany w każdym z nich. Co najmniej jeden musi go deklarować, a wszystkie, które go deklarują, muszą się zgadzać co do typu wartości, a dla relacji, przez którą ścieżka idzie dalej, także co do schematów docelowych. W przeciwnym razie żądanie zwraca `422 relationship_path_type_conflict`. Rekordy powiązane ze schematem bez tego segmentu nie mają w nim wartości. Odpowiedzi ze schematem podają ścieżkę kolumny tabeli w `table_path_attributes`, a `declared_on` wymienia schematy, które mają jej ostatni atrybut, gdy nie mają go wszystkie.
- `outdated: true` zachowuje rekordy przypięte do starszej opublikowanej rewizji schematu.
- `page.size` domyślnie wynosi 20 i może mieć najwyżej `RECORD_MAX_PAGE_SIZE` (domyślnie 100).
- `context_code` (domyślnie `default`) to kontekst, w którym rozstrzygane są filtry, sortowanie i `table_values`, z dziedziczeniem z kontekstów nadrzędnych zależnie od atrybutu. `query` dopasowuje wartości we wszystkich kontekstach.
- `sort.field` musi być kolumną skalarną w widoku tabeli schematu, `blueprint_version`, `system_tag:<tag>` lub `publication_status` (z `sort.context_code` wskazującym kanał). `system_tag:<tag>` oddziela rekordy z tym tagiem od pozostałych, w każdej grupie według ID rekordu.
- `system_tags` (najwyżej 20) zostawia rekordy, które mają wszystkie podane tagi, także [tagi Core](#tagi-systemowe), takie jak `attricat.needs_attention`.
- Odpowiedzi zawierają `items`, `next_cursor`, `result_version_scope`, a dla każdego elementu `system_tags` i `table_values`. Przekaż `next_cursor` z powrotem jako `page.cursor` przy tym samym sortowaniu.
- Dla kolumny ścieżki przez relacje z `link: true` element ma też `table_links`: dla ścieżki tej kolumny listę `{id, value}`, czyli każdą wartość z identyfikatorem rekordu, z którego została odczytana. Elementy bez takich wartości pomijają `table_links`.
- Dla kolumn z [`suffix`](/pl/builders/views/#jednostki-w-kolumnach-tabeli) element ma też `suffix_values`: wartość każdej ścieżki jednostki, która ma wartość dla wywołującego, według ścieżki, rozstrzygniętą w `context_code`. Kolumna pokazuje po każdej liczbie wartość pierwszej wymienionej ścieżki. Elementy bez takich wartości pomijają `suffix_values`.
- `include_total` zwraca w `total_count` łączną liczbę wyników dla pierwszej strony, ograniczoną do 500; `total_count_capped` informuje o osiągnięciu limitu.
- `include_blueprint: false` pomija `blueprint` w odpowiedzi, na przykład na kolejnych stronach, gdy klient ma już blueprint z pierwszej strony.
- `include_previews: false` pomija `preview` i rekordy `related` każdego elementu, chyba że kolumna tabeli używa renderera z rozszerzenia. `display` i `table_values` są zwracane zawsze.

#### Faseta tagów systemowych

`POST /v1/records/facets/system-tags` wyświetla tagi systemowe aktywnych rekordów danego schematu wraz z liczbą rekordów z każdym z nich, od najczęściej używanych:

```json
POST /api/v1/records/facets/system-tags
{ "blueprint": { "code": "product" }, "prefix": "needs", "limit": 50 }

{ "items": [{ "tag": "needs-review", "count": 12 }], "truncated": false }
```

- Pomiń `blueprint.version`, aby liczyć rekordy wszystkich rewizji.
- `prefix` zostawia tagi, które się od niego zaczynają, bez rozróżniania wielkości liter.
- `limit` wynosi od 1 do 100 (domyślnie 50). `truncated` ma wartość `true`, gdy pasuje więcej tagów.
- `attricat.sample` nigdy nie jest wyświetlany; rekordy pokazują go jako plakietkę danych przykładowych.
- Faseta odczytuje każdy rekord schematu, więc wywołuj ją, gdy ktoś otwiera wybór tagu, a nie przy każdym wyszukiwaniu. Gdy `truncated` ma wartość `false`, odpowiedź zawiera wszystkie tagi, więc filtruj ją samodzielnie podczas wpisywania; to samo dotyczy pełnej odpowiedzi dla krótszego prefiksu.

#### Tagi systemowe

Rekord może mieć do 100 tagów systemowych, każdy o długości do 128 bajtów, nie
licząc tagów Core. Ich postać mówi, kto jest ich właścicielem:

| Postać | Właściciel | Przykład |
|---|---|---|
| Dowolny tag bez prefiksu `attricat.` | Ty, przez `system_tags` przy zapisie rekordu, oraz akcje przepływów pracy | `needs-review` |
| `<id-rozszerzenia>:<tag>` | Rozszerzenie, przez swoje adnotacje | `acme.shop:pending` |
| `attricat.<nazwa>`, bez `:` | Attricat Core | `attricat.needs_attention` |

Tagi Core są zastrzeżone. Zapis, który dodaje lub usuwa taki tag, kończy się
błędem `invalid_system_tags`, a zapis zastępujący całą listę `system_tags`
zachowuje tagi Core rekordu, nawet jeśli lista ich nie zawiera. Jedynym
wyjątkiem jest znacznik danych przykładowych, który zapis może usunąć. Według
tagów Core nadal można filtrować i sortować:

- `attricat.sample` oznacza dane przykładowe zainstalowane przez pakiet rozwiązań.
- `attricat.needs_attention` oznacza rekord z co najmniej jednym otwartym
  ustaleniem reguły. Zmienia się po sprawdzeniu rekordu i gdy ktoś potwierdzi
  jego ostatnie otwarte ustalenie.

### Import i eksport CSV

Format pliku opisuje [przewodnik po imporcie i eksporcie CSV](/pl/guides/csv-import-export/).

- `POST /v1/records/export` przyjmuje treść wyszukiwania i zwraca `text/csv`. `separator` to `,` (domyślnie), `;` lub tabulator (`%09`). Więcej niż 50 000 rekordów zwraca `422 csv_export_too_large`.
- `POST /v1/record-imports?blueprint=product&file_name=products.csv`, z plikiem jako treścią żądania (do 10 MB), zwraca `201` z kolumnami pliku (`columns`) i proponowanym przypisaniem (`suggested_mapping`). Pliki, których nie da się odczytać, zwracają `422` z kodem `csv_*`, na przykład `csv_not_utf8`.
- `POST /v1/record-imports/{id}/preview` z `{"mapping": {"columns": [{"column": 0, "attribute_code": "sku"}], "update_key": "sku"}}` sprawdza w tle każdy wiersz, niczego nie zapisując. Odczytuj import, aż `status` będzie `previewed`; `preview` liczy wtedy wiersze, które utworzą lub zaktualizują rekordy albo mają problemy, a `issues` wymienia problemy z numerem wiersza (`row`) i kolumny (`column`).
- `POST /v1/record-imports/{id}/start` importuje w tle sprawdzone wiersze, pomijając te z problemami, aż `status` będzie `completed` lub `failed`.
- Importy wymagają `records.write`, działają z Twoimi uprawnieniami i widzisz je tylko Ty.

### Pliki

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `POST` | `/records/{record_id}/file-attributes/{attribute_code}/uploads` | Przesyłanie z `multipart/form-data`: jedna lub więcej części `files` i opcjonalna część `context_id`. Zwraca `201`. |
| `POST` | `/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads` | Przesyła pliki dla rekordu, który zamierzasz utworzyć. Treść jak wyżej. Zwraca `201` z `files` i `expires_at`. |
| `PUT` | `/records/{record_id}/file-attributes/{attribute_code}/references` | Zmienia kolejność plików atrybutu plikowego lub je usuwa: `{"context_id"?, "expected_file_ids", "file_ids"}`. `expected_file_ids` to bieżąca lista, a `file_ids` nowa lista złożona z jej elementów. Zwraca `{"record_updated_at"}` albo `409` `file_references_changed`, jeśli lista się zmieniła. Usunięte pliki zostają w historii. |
| `GET` | `/files/{file_id}` | Metadane i stan przetwarzania. |
| `GET` | `/files/{file_id}/download` | Oryginalny plik. Obsługuje jeden zakres `Range`. |
| `GET` | `/files/{file_id}/variants/{kind}/download` | Wariant `thumbnail` lub `display`. |
| `GET`, `POST` | `/files/{file_id}/retention-holds` | Lista blokad retencji pliku albo założenie jawnej blokady przez `{"days": 365, "reason": "…"}` (`files.hold`). |
| `POST` | `/files/{file_id}/retention-holds/{hold_id}/release` | Zwolnienie jawnej blokady przed terminem (`files.hold`). Blokad założonych przez status nie można zwolnić. |

Pobieranie zwraca `409 file_processing`, dopóki plik nie ma stanu `ready`. Przy włączonym skanowaniu antywirusowym nowy plik ma stan `scanning`, dopóki skanowanie nie uzna go za czysty, a `infected`, jeśli je odrzuci.

#### Pliki nowego rekordu

Rekord, którego schemat wymaga pliku, tworzy się razem z plikami w jednym żądaniu. Najpierw prześlij każdy plik do `/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads`, co wymaga uprawnienia do tworzenia rekordów. Następnie przekaż zwrócone identyfikatory do `POST /v1/records`:

```json
{
  "blueprint": { "code": "product" },
  "values": [],
  "files": [{ "attribute_code": "photos", "file_ids": ["…"] }]
}
```

Dodaj `context_id` do wpisu dla kontekstu innego niż domyślny. Przesłanych plików możesz użyć tylko Ty, dla tego samego schematu, atrybutu i kontekstu, i tylko raz. Pliki, których żaden rekord nie użyje w ciągu godziny, są usuwane. W przeciwnym razie żądanie zwraca `422 invalid_file_references`.

### Konteksty i publikacja

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET`, `POST` | `/contexts` | Wyświetla lub tworzy konteksty. |
| `GET` | `/contexts/{code}` | Odczyt po kodzie. |
| `PUT`, `DELETE` | `/contexts/id/{id}` | Aktualizuje lub usuwa. |
| `GET` | `/publication-channels` | Konteksty będące kanałami. |
| `PUT` | `/publication-channels/{context_id}` | `{"enabled": true}`, aby uczynić kontekst kanałem. Opcjonalne `required_rule_codes` (do 32 kodów reguł) i `require_valid_record` ustawiają kontrole wymagane przed publikacją; pominięte pola zachowują bieżącą wartość. Nieprawidłowe lub powtórzone kody albo kody, które nie wskazują żadnej reguły w obszarze roboczym, zwracają `422 invalid_input`. |
| `GET`, `POST` | `/v1/records/{id}/publications` | Stan publikacji lub publikacja z `{"context_id": "…"}`. |
| `POST` | `/v1/records/publications` | Stany publikacji dla maksymalnie 100 identyfikatorów rekordów: `{"record_ids": [...]}` zwraca `{"items": [{"record_id", "publications"}]}`. Zwraca tylko istniejące rekordy, które możesz odczytać; pozostałe identyfikatory są pomijane. |
| `POST` | `/v1/records/{id}/publications/unpublish` | Wycofuje publikację z jednego kanału. |
| `POST` | `/v1/records/{id}/publications/publish-all` | Publikuje we wszystkich kanałach. |
| `GET` | `/v1/records/{id}/publications/readiness` | Dla każdego włączonego kanału: `{context_id, context_code, ready, violations}`. |
| `POST` | `/blueprints/{id}/versions/{version}/record-publications`, `…/publish-all` | Publikuje wszystkie rekordy danej wersji. |

### Zapisane wyszukiwania

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET`, `POST` | `/saved-views` | Wyświetla (opcjonalnie z `q`) lub tworzy nazwane wyszukiwania. Utworzenie przyjmuje `kind` (`explorer_search`), `name`, opcjonalny `description`, `visibility` (`private` lub `workspace`) i `state`. |
| `GET`, `PUT`, `DELETE` | `/saved-views/{id}` | Odczytuje własne wyszukiwanie lub udostępnione obszarowi roboczemu; aktualizuje lub usuwa własne. |
| `POST`, `GET` | `/view-state-links`, `/view-state-links/{id}` | Tworzy lub odczytuje migawkę do udostępnienia. |

Stan ma maksymalnie 32 KiB i używa kluczy adresu URL przeglądarki rekordów: `blueprint`, `version`, `allVersions`, `query`, `context`, `locked`, `sort`, `attributeFilters`, `relationshipFacets`, `browseBy`, `exportStatus`, `systemTags` i `dataQuality`.

### Powiadomienia

Każda ścieżka działa na Twojej [skrzynce powiadomień](/pl/guides/inbox/) w bieżącym obszarze roboczym i wymaga tylko aktywnego członkostwa. Powiadomienie innego członka zwraca `404`.

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET` | `/notifications` | Od najnowszych, po 30 na stronę, z `has_more` i `unread_count`. `unread_only=true` pomija przeczytane; kolejną stronę pobierzesz z `before_time` i `before_id` ostatniego elementu. |
| `GET` | `/notifications/unread-count` | `{"count"}`. |
| `GET`, `DELETE` | `/notifications/{id}` | Odczytuje jedno powiadomienie lub trwale je usuwa. |
| `PATCH` | `/notifications/{id}` | `{"read": true}` lub `{"read": false}`. |
| `POST` | `/notifications/read-all` | Oznacza wszystkie nieprzeczytane jako przeczytane; opcjonalne `{"up_to": "<RFC 3339>"}` pozostawia późniejsze nieprzeczytane. Zwraca `{"updated"}`. |

Każde powiadomienie ma `id`, `kind` (np. `record.assigned`), tekstowy `title`, opcjonalne `body`, autora zmiany, opcjonalny `subject` (`{"kind": "record" | "agent_conversation" | "rule", "id"}`), zależne od rodzaju `data`, `read`, `read_at` i `created_at`. Mogą pojawić się nowe rodzaje; dla nieznanych pokazuj `title`.

### Tłumaczenia

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET` | `/lexicon/entries` | Lista wpisów, opcjonalnie dla jednego języka `language` (`records.read`). |
| `PUT` | `/lexicon/entries` | Utworzenie lub zastąpienie wpisu: `key`, opcjonalny `context`, `language`, opcjonalna `plural_category` (domyślnie `other`) i `text` (`blueprints.write`). |
| `DELETE` | `/lexicon/entries` | Usunięcie wpisu wskazanego parametrami `key`, `context`, `language` i `plural_category` (`blueprints.write`). |
| `GET` | `/lexicon/export` | Eksport jednego języka `language` jako pliku importu (`blueprints.read`). |
| `POST` | `/lexicon/import` | Import pliku dla jednego języka; `mode=replace` usuwa też wpisy, których nie ma w pliku (`blueprints.write`). |
| `GET` | `/lexicon/report` | Nieprzetłumaczone odwołania, brakujące kategorie liczby mnogiej i osierocone wpisy dla języków `languages` rozdzielonych przecinkami (`blueprints.read`). |

Zobacz [Tłumaczenie etykiet](/pl/builders/translations/).

### Reguły i przepływy pracy

Trasy `GET` reguł, wykonań i ustaleń wymagają `rules.read`; pozostałe trasy reguł wymagają `rules.manage`.

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET` | `/rules` | Jeden element na regułę; listę można zawęzić przez `blueprint_id`. Każdy element ma pola bieżącej rewizji: `id`, `blueprint_id`, `context_id`, `code`, `name`, `version`, `definition`, `definition_hash`, `compiled_plan`, `enabled`, `created_at` i `updated_at`, oraz `not_applicable`: `[{blueprint_version, reason, message}]`, czyli rewizje pomijane przez regułę spośród najnowszej opublikowanej rewizji i rewizji, które mają aktywne rekordy. |
| `GET` | `/rules/{id}` | Jedna reguła w tym samym kształcie. |
| `POST` | `/rules` | `{"blueprint_id": "…", "context_id": null, "definition": "<yaml>"}`. Tworzy wyłączoną regułę w rewizji 1. Definicja jest sprawdzana względem najnowszej opublikowanej rewizji schematu. |
| `POST` | `/rules/validate` | Ta sama treść; sprawdza regułę bez zapisywania. |
| `PUT` | `/rules/{id}` | `{"definition": "<yaml>", "expected_version": 3, "accept_existing_violations": false}`. Zapisuje nową bieżącą rewizję. Z `expected_version` zapis kończy się błędem `stale_rule`, jeśli bieżąca stała się inna rewizja. |
| `GET` | `/rules/{id}/revisions` | Historia zmian, od najnowszej: `{rule_id, version, name, definition, definition_hash, created_by_user_id, created_at}`. |
| `GET` | `/rules/{id}/revisions/{version}` | Jedna rewizja. |
| `POST` | `/rules/{id}/enable`, `/rules/{id}/disable` | Włącza lub wyłącza regułę. `/enable` przyjmuje opcjonalne `{"accept_existing_violations": true}` dla egzekwowanej reguły, której próbne wykonanie znalazło naruszenia. |
| `POST` | `/rules/{id}/run-now` | `{"record_id": null, "dry_run": false, "idempotency_key": "…"}`. Zwykłe wykonanie wymaga włączonej reguły. Próbne wykonanie może dodać `"definition": "<yaml>"`, aby sprawdzić jeszcze niezapisaną definicję; w przeciwnym razie sprawdza bieżącą rewizję. Zwraca `202` z `id`. |
| `GET` | `/rule-runs`, `/rule-findings` | Wykonania i ustalenia. Wykonanie podaje sprawdzony `definition_hash` i `candidates_skipped`, czyli liczbę rekordów pominiętych, bo reguła nie pasuje do ich rewizji schematu. Jego pole `truncated` ma wartość `true`, gdy zatrzymało się ono na limicie rekordów, zanim sprawdziło wszystkie. Strony wybierasz przez `limit` i `offset`; nagłówek `x-next-offset` podaje przesunięcie następnej strony. `unresolved=true` pomija rozwiązane ustalenia. Ustalenia można też zawęzić przez `record_id`, `rule_id`, `blueprint_id`, `context_id`, `severity` (`info`, `warning`, `error`, `critical`) i `state` (`open`, `acknowledged`, `resolved`). Reguły w `GET /rules` i `GET /rules/{id}` mają pola `open_findings` i `acknowledged_findings`. `GET /rule-runs` można zawęzić przez `rule_id` i `record_id`. `scope=all_records` zostawia wykonania obejmujące wszystkie rekordy, a `scope=record` wykonania sprawdzające jeden rekord. |
| `GET` | `/rule-runs/{id}` | Jedno wykonanie. Próbne wykonanie dodaje `dry_run_failures`: pierwsze 50 rekordów, które by oznaczyło, każdy z `record_id`, `message` i `evidence`. |
| `GET` | `/rule-findings/count` | `{count}` ustaleń pasujących do filtrów listy: `record_id`, `rule_id`, `blueprint_id`, `context_id`, `severity` i `state`. Bez `state` liczy otwarte i potwierdzone ustalenia; `unresolved=false` liczy wszystkie stany. |
| `POST` | `/rule-runs/{id}/replay`, `/rule-findings/{id}/acknowledge` | Ponawia martwą wiadomość; potwierdza ustalenie. |
| `POST` | `/rule-findings/acknowledge` | Potwierdza wiele otwartych ustaleń. Treść `{finding_ids}` (od 1 do 5000) albo `{matching: {record_id, rule_id, blueprint_id, context_id, severity}}`, które potwierdza do 5000 pasujących otwartych ustaleń. Zwraca `{acknowledged}`. |
| `POST` | `/rule-findings/recheck` | Ponownie sprawdza jeden rekord względem każdej włączonej reguły jego schematu. Treść `{record_id, idempotency_key}`; zwraca `202 {run_ids}`. Przekaż `record_id` do `GET /rule-runs` lub `/rule-findings`, aby śledzić jeden rekord. |
| `GET` | `/v1/records/{id}/rule-findings`, `/v1/records/{id}/rule-findings/count`, `/v1/records/{id}/rule-runs`, `/v1/records/{id}/rules` | Otwarte i potwierdzone ustalenia jednego rekordu (z `limit` i `offset`), ich `{count}`, wykonania, które go sprawdziły, oraz reguły jego schematu. Wymagają `records.read` dla rekordu, a nie `rules.read`. |
| `POST` | `/workflows/validate` | Weryfikuje YAML przepływu pracy. |
| `GET`, `POST` | `/workflows`, `/workflows/{id}/versions` | Wyświetla lub tworzy przepływy pracy i ich wersje. |
| `GET` | `/workflows/{id}`, `/workflows/{id}/versions/{version}` | Jeden przepływ pracy lub jedna z jego wersji. |
| `POST` | `/workflows/{id}/versions/{version}/publish`, `/enable`; `/workflows/{id}/disable` | Cykl życia. |
| `POST` | `/workflows/{id}/run-now` | Wykonanie ręczne. |
| `GET` | `/workflow-runs` | Historia wykonań. `workflow_id` ogranicza ją do jednego przepływu pracy. |
| `GET` | `/workflow-runs/summary` | Dla każdego przepływu pracy `dead_letters`, `latest_status` i `latest_created_at`, liczone ze wszystkich jego wykonań. |
| `GET` | `/workflow-runs/{id}/targets` | Wyniki akcji `referencing_records_update` dla poszczególnych rekordów. |
| `POST` | `/workflow-runs/{id}/replay` | Ponawia martwą wiadomość. |

### Agenci

Gdy operator wdrożenia wyłączył agentów w obszarze roboczym, te trasy zwracają `403 agents_disabled`.

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `POST` | `/agent/conversations` | Tworzy rozmowę, opcjonalnie o rekordzie (`record_id`, `context_id`). |
| `GET` | `/agent/conversations/search` | Strony rozmów, od najnowszej. `q` dopasowuje tytuły i wiadomości użytkowników. Wyświetla rozmowy niezwiązane z rekordem, chyba że podano `scope=all`; `record_id` (i opcjonalnie `context_id`) wyświetla rozmowy o jednym rekordzie. |
| `GET`, `PATCH`, `DELETE` | `/agent/conversations/{id}` | Odczytuje, zmienia nazwę lub archiwizuje. |
| `PUT` | `/agent/conversations/{id}/auto-approval` | `{"enabled": true}` sprawia, że zmiany agenta w rozmowie o rekordzie są zatwierdzane automatycznie w Twoim imieniu. Włączenie wymaga `records.write` dla rekordu; wyłączyć może każdy, kto może odczytać rozmowę. |
| `GET`, `POST` | `/agent/conversations/{id}/messages` | Wiadomości. Wysłanie wiadomości rozpoczyna wykonanie i zwraca `202`. |
| `POST` | `/agent/conversations/{id}/uploads` | Przesyła załącznik. |
| `GET` | `/agent/conversations/{id}/runs` | Wykonania. |
| `GET` | `/agent/runs/{run_id}` | Jedno wykonanie i jego status. |
| `GET` | `/agent/runs/{run_id}/events` | Zdarzenia wysyłane przez serwer (SSE). Połącz ponownie z `Last-Event-ID`. |
| `GET` | `/agent/approvals` | Oczekujące zatwierdzenia. |
| `POST` | `/agent/tool-calls/{id}/approve`, `/reject` | Decyzja. |
| `POST` | `/agent/smart-fill` | Proponuje wartości pól rekordu na podstawie tekstu i załączników, bez ich zapisywania: `{"record_id", "context_id", "is_default_context", "content", "conversation_id"?, "draft_values"?, "attachment_ids"?}`. Zwraca `{"fields", "explanation"}`. |

### Obszar roboczy i dostęp

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `POST` | `/auth/discover`, `/auth/login`, `/auth/renew`, `/auth/logout` | Sesje. `/auth/login` zwraca sesję albo, gdy potrzebny jest kolejny krok, `{"sign_in_step": "two_step" \| "choose_workspace", "ticket", "expires_at"}` (przy wyborze także `workspaces`). |
| `POST` | `/auth/login/two-step` | `{"ticket", "code"}`: kod z aplikacji uwierzytelniającej lub kod odzyskiwania dla logowania, które o niego poprosiło. Zwraca sesję albo wybór obszaru roboczego; `422 two_step_code_invalid` lub `410 sign_in_expired`, gdy bilet został już wykorzystany, wygasł albo wyczerpał próby. |
| `POST` | `/auth/login/workspace` | `{"ticket", "workspace_id"}`: obszar roboczy, do którego prowadzi logowanie. `404` dla obszaru, do którego konto nie należy, `410 sign_in_expired` dla wykorzystanego biletu. |
| `GET` | `/auth/workspaces` | Aktywne obszary robocze zalogowanego konta, z `current` i `switchable`. Tylko sesje przeglądarki. |
| `POST` | `/auth/workspaces/switch` | `{"workspace_id"}`: przenosi tę sesję logowania hasłem do innego obszaru roboczego konta; zwraca nową sesję z nowymi plikami cookie, a czas od zalogowania się nie zmienia. `404` dla obszaru, do którego konto nie należy, `409 workspace_switch_requires_sign_in` dla sesji logowania jednokrotnego lub obszarów, które ograniczają logowanie hasłem. |
| `GET` | `/auth/two-step` | Twoje [logowanie dwuetapowe](/pl/operate/workspaces/#logowanie-dwuetapowe): `available`, `enabled`, `recovery_codes_remaining`, `required`. |
| `POST` | `/auth/two-step/totp`, `/auth/two-step/totp/confirm` | Rozpoczyna konfigurację aplikacji uwierzytelniającej (zwraca `secret` i `otpauth_uri`), a następnie włącza logowanie dwuetapowe przez `{"code"}`, co jednorazowo zwraca dziesięć `recovery_codes`. Tylko sesje przeglądarki. |
| `POST` | `/auth/two-step/recovery-codes` | `{"code"}`: zastępuje kody odzyskiwania. |
| `POST` | `/auth/two-step/disable` | `{"code", "password"}`: wyłącza logowanie dwuetapowe. `409 two_step_required`, dopóki wymaga go któryś z obszarów roboczych konta. Zwraca `204`. |
| `POST` | `/auth/two-step/verify` | `{"code"}`: przechodzi drugi etap dla tej sesji w obszarze roboczym, który go wymaga. Zwraca sesję. |
| `POST` | `/auth/password` | Zmienia własne hasło z zalogowanej przeglądarki, `{"current_password", "new_password"}`. Kończy pozostałe sesje przeglądarek, zachowuje osobiste tokeny API i zwraca nową sesję. |
| `POST` | `/auth/account/delete` | Usuwa własne konto ze wszystkich obszarów roboczych z zalogowanej przeglądarki, z `{"current_password"}`, jeśli konto ma hasło. `409 account_billing_contact`, dopóki jesteś kontaktem rozliczeniowym obszaru roboczego, i `409 account_sole_owner`, dopóki jesteś jego jedynym właścicielem. Tej operacji nie można cofnąć; zobacz [Usuwanie konta](/pl/operate/workspaces/#usuwanie-konta). |
| `POST` | `/auth/password-reset`, `/auth/password-reset/confirm` | Prośba o link do resetowania z `{"email"}`, a następnie ustawienie hasła z `{"token", "password"}`. Obie trasy zwracają `204`. |
| `POST` | `/auth/password-reset/inspect` | Zwraca `{"email"}` konta, które zmieni link do resetowania z `{"token"}`, bez wykorzystania linku. Dla nieważnego linku zwraca `422 password_reset_invalid`. |
| `POST` | `/onboarding/complete` | Ustawia hasło nowego użytkownika na podstawie linku wdrożeniowego: `{"invitation_secret", "onboarding_secret", "password"}`. |
| `POST`, `GET` | `/auth/oidc/start`, `/auth/oidc/callback/{workspace_id}` | Logowanie przez dostawcę tożsamości obszaru roboczego. `start` zwraca `authorization_url` i przyjmuje `invitation_secret`, aby przyjąć zaproszenie. |
| `POST` | `/auth/oidc/invitation` | Na podstawie `secret` zaproszenia zwraca jego `login_identifier`, `display_name` dostawcy oraz `password_allowed`: czy `POST /auth/login` z `invitation_secret` może je przyjąć. |
| `GET`, `POST` | `/auth/oidc/link` | Czy konto wywołującego jest połączone z dostawcą; rozpoczęcie łączenia. |
| `DELETE` | `/workspace/members/{id}/identity` | Usunięcie połączenia członka z dostawcą (`workspace.manage`). |
| `GET`, `PUT` | `/workspace/two-step-requirement` | Odczytuje lub ustawia `{"required"}`, czyli czy każdy członek logujący się hasłem musi używać logowania dwuetapowego (`workspace.manage`). Zmiana wymaga aktywnego właściciela, a włączenie także tego, by ten właściciel sam używał logowania dwuetapowego (`409 two_step_not_enabled`). Zwraca `required` i `members_without_two_step`. |
| `GET` | `/auth/session` | Bieżąca tożsamość i możliwości. |
| `PATCH` | `/auth/preferences` | Twoje preferencje wyświetlania: `time_zone` (nazwa strefy IANA, na przykład `Europe/Warsaw`), `language` (`en` albo `pl`), `color_mode` (`light` albo `dark`) i `format_locale` (ustawienia regionalne, na przykład `pl-PL`, według których formatowane są liczby). Pominięte pole zachowuje wartość; `null` ją czyści. Zwraca sesję. |
| `PUT`, `DELETE` | `/auth/display-name` | Ustawia nazwę wyświetlaną, `{"display_name"}` od 2 do 64 liter, cyfr i spacji, albo ją usuwa. Zwraca sesję. |
| `PUT`, `DELETE` | `/auth/avatar` | Przesyła awatar jako `multipart/form-data` z jedną częścią `file` (zwraca `201`) albo go usuwa. |
| `POST` | `/auth/access` | Które z podanych rekordów, schematów lub kontekstów (`kind`, `ids`, najwyżej 500) objęte są uprawnieniem `permission` wywołującego, z uwzględnieniem nadań na rekord, rodzinę schematu i poddrzewo kontekstów. |
| `GET`, `POST`, `DELETE` | `/personal-access-tokens[/{id}]` | Osobiste tokeny API. Sekret jest zwracany tylko raz. |
| `GET` | `/workspace/members`; `PUT /workspace/members/{id}` | Członkowie i ich stan. |
| `POST`, `DELETE` | `/workspace/members/{id}/grants[/{grant_id}]` | Przydziały ról. |
| `POST` | `/workspace/members/{id}/transfer-ownership` | Przeniesienie własności. |
| `GET`, `POST`, `PUT` | `/workspace/roles[/{id}]`, `…/duplicate`, `…/retire` | Role. |
| `GET` | `/workspace/permissions`, `/workspace/assignable-roles`, `/workspace/token-permissions`, `/workspace/grant-targets/{scope}` | Dane pomocnicze dla ekranów administracyjnych. |
| `GET`, `POST`, `DELETE` | `/workspace/invitations[/{id}]`; `POST /workspace/invitations/accept` | Zaproszenia. |
| `POST` | `/workspace/users` | Tworzy użytkownika. |
| `GET`, `PUT` | `/workspace/navigation`; `GET /workspace/navigation/sidebar` | Skróty na pasku bocznym. |
| `GET`, `PUT` | `/workspace/agent-settings` | Sposób zatwierdzania edycji zbiorczych agenta (`agents.manage`): `{"bulk_edits": "per_proposal" \| "per_record", "bulk_edit_max_records": 1–5000}`. |
| `GET` | `/workspace/usage` | [Wykorzystanie](/pl/operate/workspaces/#wykorzystanie) obszaru roboczego względem limitów (`usage.read`): `{"records", "files", "reconciled_at"}`, każdy licznik z `used`, `limit`, `allowed`, `state`, `exceeded_at` i `grace_ends_at`. |
| `GET` | `/workspace/agent-usage` | Prośby, wywołania modelu, tokeny i wywołania narzędzi agenta w jednym miesiącu UTC: łącznie, według modelu i według członka, z miesięcznym budżetem tokenów (`agents.manage`). `?month=YYYY-MM`, domyślnie bieżący miesiąc. |
| `GET`, `PATCH` | `/workspace/tag-colors` | Kolory tagów systemowych rekordów. `GET` (`records.read`) zwraca `{"defaults": {tag: kolor}, "overrides": {tag: kolor}}`; kolorem tagu jest jego nadpisanie, a w razie jego braku kolor domyślny. `PATCH` (`tag_colors.manage`) przyjmuje `{"set": {tag: kolor}, "reset": [tag]}` i zwraca wynik. Kolory: `gray`, `blue`, `teal`, `green`, `yellow`, `orange`, `red`, `purple`, `pink`. |
| `POST` | `/workspace/catalog-reset` | Przywraca katalog obszaru roboczego do stanu nowego obszaru (`workspace.manage`); zobacz [Zacznij od nowa](/pl/builders/solution-packs/#zacznij-od-nowa). Przyjmuje `{"dry_run": bool, "confirm": identyfikator_logowania}`. Bez `dry_run` pole `confirm` musi być równe identyfikatorowi logowania obszaru roboczego, w przeciwnym razie żądanie kończy się błędem `catalog_reset_not_confirmed`. Jeśli serwer nie działa z `ATTRICAT_SETUP_MODE=true`, dozwolona jest tylko próba (`403 setup_mode_required`). Zwraca `{"dry_run": bool, "deleted": {tabela: wiersze}, "updated": {tabela: wiersze}}`; próba (`dry_run`) niczego nie zmienia. |
| `GET`, `POST` | `/workspace/exports` | 20 ostatnich [eksportów](/pl/operate/workspaces/#eksport-obszaru-roboczego) obszaru roboczego albo rozpoczęcie nowego (`workspace.manage`). `POST` zwraca `202` z nowym eksportem albo `200` z eksportem, który już trwa. |
| `GET` | `/workspace/exports/{id}`, `/workspace/exports/{id}/download` | Jeden eksport z jego `status` (`queued`, `running`, `ready`, `failed`, `expired`), postępem (`records_done` z `records_total`, `files_done` z `files_total`, `bytes_written`) i `expires_at`; pobranie gotowego (`ready`) jako archiwum ZIP, z obsługą `Range` (`workspace.manage`). |
| `GET` | `/directory` | Użytkownicy i zespoły, do których mogą odwoływać się atrybuty użytkownika lub zespołu (`records.read`). |
| `GET` | `/directory/users/{user_id}` | Profil jednego członka obszaru roboczego wraz z jego zespołami (`records.read`). |
| `GET`, `POST`, `PATCH`, `DELETE` | `/workspace/teams[/{id}]` | Zespoły (`members.manage`). `PATCH` przyjmuje `name` lub `member_user_ids`, które zastępuje cały skład. |
| `GET` | `/audit-events` | Dziennik audytu. |

### Rozszerzenia

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET`, `POST`, `DELETE` | `/extension-registries[/{id}]`; `GET /extension-registries/discover`; `GET /extension-registries/extensions/{owner}/{repo}[/icon]` | Rejestry i wykrywanie. |
| `GET` | `/extension-registries/updates` | Zainstalowane rozszerzenia, które mają nowszą wersję w rejestrze: `extension_id`, `installed_version`, `latest_version`, `repository` i `registry_source`. |
| `GET`, `POST` | `/extensions` | Wyświetla lub instaluje. |
| `POST` | `/extensions/sideload` | Instaluje przesłane archiwum `application/zstd`. |
| `POST` | `/extensions/{id}/upgrade-archive` | Uaktualnia z przesłanego archiwum `application/zstd` nowszej wersji. |
| `POST` | `/extensions/{id}/{contribution_id}/input-uploads` | Przesyła wieloczęściowy `file`, o który prosi akcja; zwraca `{"file"}`. Wymaga `records.write`. Przekaż jego identyfikator jako `input_file_id` przy rozpoczynaniu operacji. |
| `GET`, `DELETE` | `/extensions/{id}` | Odczytuje lub usuwa. |
| `POST` | `/extensions/{id}/upgrade`, `/enable`, `/disable`, `/quarantine` | Cykl życia. |
| `PUT` | `/extensions/{id}/configure` | Konfiguracja. |
| `POST`, `DELETE` | `/extensions/{id}/grants[/{kind}/{grant_id}]` | Przyznane uprawnienia. |
| `GET` | `/extensions/runtime` | Włączone kontrybucje klienta z rozszerzeń. |
| `PUT` | `/workspace/extensions-mode` | `{"enabled": false}` wyłącza wszystkie rozszerzenia w obszarze roboczym. |
| `GET` | `/workspace/extension-allowlist` | Lista dozwolonych rozszerzeń ustawiona przez operatora wdrożenia, `{"extension_ids": [...]}`, lub `{"extension_ids": null}`, gdy jej nie ma. Tylko do odczytu. |
| `GET`, `PUT` | `/workspace/extension-layout` | Układ kontrybucji. |
| `GET`, `PUT`, `DELETE` | `/extensions/{id}/secrets[/{name}]` | Sekrety rozszerzenia: przy odczycie deklarowane i ustawione, tylko z nazwami; wartości tylko do zapisu. Wymaga `extensions.manage`, także do odczytu. |
| `POST` | `/extensions/{id}/operations` | Rozpoczyna operację. `{"operation_id", "input", "idempotency_key", "source_reference"?, "destination_reference"?}`. Zwraca `202` z `id`. |
| `GET` | `/extension-operation-runs[/{id}]`, `…/artifacts`, `…/deliveries` | Wykonania, wyniki, dostarczenia. |
| `GET` | `/extension-operation-runs/{id}/artifacts/{artifact_id}/download` | Pobiera wynik. |
| `POST` | `/extension-operation-runs/{id}/cancel`, `…/replay` | Anuluje wykonanie (`204`) lub je ponawia (`202`). |
| `POST`, `GET`, `PATCH` | `/extensions/{id}/operation-schedules`, `/extension-operation-schedules[/{id}]` | Harmonogramy. |
| `POST` | `/extensions/{id}/{contribution_id}/operations` | Rozpoczyna interaktywną operację z akcji lub okna dialogowego na wybranych rekordach: `{"release_id", "operation_id", "input", "idempotency_key", "input_file_id"?, "selection": {"blueprint_id", "blueprint_version", "context_id", "record_ids"}}`. Zwraca `202` z `run_id`. |
| `POST` | `/extensions/{id}/{contribution_id}/command` | Uruchamia polecenie zainstalowanego rozszerzenia: `{"release_id", "command_id", "payload"}`. Wymaga `records.write`. |
| `GET`, `POST` | `/extensions/{id}/{contribution_id}/artifact`, `/extensions/{id}/{contribution_id}/storage/{release_id}` | Pakiet kliencki wkładu i pamięć rozszerzenia. Wymagają `records.read`. |
| `POST` | `/extensions/{id}/{contribution_id}/frame-failures` | Zgłasza, że ramka wkładu nie uruchomiła się albo przestała działać: `{"kind": "start_failed" \| "stopped_working"}`. Liczone w `attricat_extension_frame_failures_total`; odpowiada `204`. Wymaga `records.read`. |
| `GET` | `/extension-runs` | Twoje ostatnie wykonania interaktywne, opcjonalnie dla jednego `extension_id`. |
| `GET` | `/extension-runs/{run_id}` | Jedno wykonanie interaktywne wraz z wynikami. Widzisz własne wykonania; osoby z `extensions.manage` widzą wszystkie. Dodaj `scope=own`, aby widzieć tylko własne. |
| `POST` | `/extension-runs/{run_id}/cancel` | Anuluje niezakończone wykonanie. Zwraca `204` albo `409`, gdy nie można go już anulować. Inicjator zawsze może je anulować, nawet po utracie dostępu do wybranego rekordu. Opcjonalne `extension_id` odrzuca wykonanie innego rozszerzenia. |
| `GET` | `/extension-runs/{run_id}/artifacts/{artifact_id}/download` | Pobiera wynik zakończonego wykonania. Przyjmuje `scope=own` tak jak wykonanie. |
| `GET` | `/extensions/{id}/export-status` | Liczby rekordów według połączenia i statusu, strona mapowań eksportu (`?connection=&status=&after=&limit=`, do 100, kontynuuj z `next`) oraz 20 ostatnich odrzuconych lub wyczerpanych dostarczeń zdarzeń (`handler_failures`); liczby i niepowodzenia są zwracane tylko z pierwszą stroną. Wskazuje rekordy z całego obszaru roboczego, więc wymaga też uprawnienia `records.read` w całym obszarze roboczym. |
| `POST` | `/extensions/{id}/export-status/retry` | `{"connection"?, "record_ids"?, "status"?, "run"?, "idempotency_key"?}`, z identyfikatorami rekordów, statusem lub jednym i drugim: przywraca do `pending` do 1000 pasujących rekordów (rekordy wybrane tylko po identyfikatorze, których nigdy nie eksportowano, zaczynają jako `pending`, gdy ich Schemat i połączenie obejmuje któreś z zadań eksportu rozszerzenia albo rozszerzenie samo obsługuje prośby o ponowienie; usunięte rekordy i wycofane mapowania nigdy nie są wybierane, a `"status": "withdrawn"` jest odrzucany: zamiast tego opublikuj rekord ponownie) i dla każdego wysyła rozszerzeniu `export.retry_requested.v1`. Z `"run": true` uruchamia też ponowną synchronizację tylko tych rekordów w zadaniach eksportu rozszerzenia dla tego połączenia; z `idempotency_key` (1–40 bajtów ASCII) to samo żądanie wysłane ponownie niczego nie ponawia dwa razy: znajduje ponowione rekordy i uruchomione wykonania, a nowe wykonanie uruchamia tylko dla zadania, które wcześniej nie mogło wystartować. Zwraca `202` z `{"record_ids", "run_ids", "job_errors"}`; zadanie, które nie może uruchomić synchronizacji, trafia do `job_errors` jako `{"job_id", "code", "message", "details"}` i nie przerywa ponowienia: `code` to `export_job_resync_failed` (z `job_id` i `job_code` w `details`), chyba że przyczyna ma bardziej szczegółowy kod błędu, który zachowuje własne `details` uzupełnione o te dwa pola. Wymaga też uprawnienia `records.read` w całym obszarze roboczym; rozszerzenie, które nie jest zainstalowane z `exports.mappings`, daje `404`, a wyłączone `422`. |
| `POST` | `/extensions/{id}/exports/{export_id}/preview` | `{"record_id", "connection"?}`: ładunek, który polecenie podglądu miejsca docelowego buduje dla jednego rekordu, zgodnie z konwencją `{"payload", "issues"}`. Nic nie jest wysyłane. Wymaga `records.write`, jak inne polecenia rozszerzeń, oraz `records.read` w całej przestrzeni roboczej; `connection` musi być połączeniem rodzaju obsługiwanego przez eksport. |
| `GET`, `POST` | `/extensions/{id}/connections` | Lista połączeń albo utworzenie połączenia: `{"connection", "kind", "display_name", "grant_type", "token_url", "device_authorization_url"?, "authorization_url"?, "client_id", "scope"?, "parameters"?, "client_secret"?, "refresh_token"?}`. Odpowiedzi nigdy nie zawierają sekretów ani tokenów, tylko informację, czy są zapisane. |
| `PATCH`, `DELETE` | `/extensions/{id}/connections/{connection}` | Zmiana `display_name`, `token_url`, `device_authorization_url`, `authorization_url`, `scope` (pusty ciąg go usuwa) lub `parameters` albo zastąpienie `client_secret` lub `refresh_token`; albo usunięcie połączenia razem z jego danymi uwierzytelniającymi. Przeniesienie `token_url` lub `device_authorization_url` na inny host wymaga ponownego podania `client_secret` i usuwa zapisane tokeny, więc połączenie czeka na autoryzację, chyba że wysłano też `refresh_token`. Mapowania eksportu zostają, więc połączenie utworzone ponownie pod tą samą nazwą zachowuje zewnętrzne identyfikatory w miejscu docelowym. |
| `POST` | `/extensions/{id}/connections/{connection}/device-authorization`, `…/device-authorization/poll` | Rozpoczęcie przepływu autoryzacji urządzenia (odpowiedź zawiera kod użytkownika i adres weryfikacji), a potem jego dokończenie, gdy użytkownik zatwierdzi dostęp. Aktywne połączenie działa dalej, dopóki nowa autoryzacja czeka na zatwierdzenie. |
| `POST` | `/extensions/{id}/connections/{connection}/authorization-code` | Wymiana kodu autoryzacji: `{"code", "redirect_uri", "code_verifier"?}`. |
| `POST` | `/extensions/{id}/connections/{connection}/authorization` | Rozpoczęcie autoryzacji w przeglądarce dla połączenia z kodem autoryzacji. Zwraca `{"authorization_url"}`; dostawca odsyła przeglądarkę do `/public/extension-oauth/callback`. Wymaga sesji przeglądarki, nie tokenu API. |
| `POST` | `/extensions/{id}/connections/{connection}/test` | Pobranie tokenu dostępu w celu sprawdzenia połączenia. |
| `GET` | `/extensions/{id}/host-permission-budgets` | Zadeklarowany i obniżony limit żądań każdego uprawnienia hosta. |
| `PUT`, `DELETE` | `/extensions/{id}/host-permission-budgets/{host_permission_id}` | Obniżenie zadeklarowanego limitu przez `{"requests", "per_seconds"}`, nigdy powyżej zadeklarowanej wartości, albo przywrócenie go. |
| `GET`, `POST` | `/extensions/{id}/annotation-namespace` | [Przestrzeń nazw adnotacji](#tagi-systemowe) rozszerzenia: czy jest zajęta i ile rekordów ma jej tagi lub metadane. `POST` przejmuje tagi i metadane zapisane już pod nazwą rozszerzenia; nic nie jest zmieniane ani usuwane. |
| `POST` | `/extensions/{id}/annotation-namespace/records/{record_id}` | Naprawia lub porządkuje przestrzeń nazw w jednym rekordzie: `{"add_tags", "remove_tags", "set_metadata", "remove_metadata", "expected_revision"?}`, z nazwami lokalnymi. Wymaga też `records.write` dla rekordu. |
| `GET` | `/public/extension-files/{token}` | Plik udostępniony publicznym linkiem wydanym przez rozszerzenie. Bez danych uwierzytelniających; działa, dopóki link nie wygasł, a rozszerzenie jest włączone i ma `attricat.files.public_links` oraz `attricat.files.read`. |
| `GET`, `POST` | `/extensions/{id}/webhook-endpoints` | Lista [punktów końcowych webhooków](/pl/builders/extensions/#webhooki) rozszerzenia z `last_request_at` i `last_reply_status`, nigdy z ich adresami URL; albo utworzenie punktu końcowego przez `{"webhook", "endpoint"}` dla webhooka, który deklaruje zainstalowane wydanie. Utworzenie zwraca `201` z punktem końcowym, jego ścieżką `path` i, gdy ustawiono `EXTENSION_WEBHOOK_BASE_URL`, adresem `url`; żadne z nich nie jest pokazywane ponownie. Zajęta nazwa daje `409 code_taken` z `details.resource` równym `webhook_endpoint`. Do 64 punktów końcowych na rozszerzenie. |
| `POST` | `/extensions/{id}/webhook-endpoints/{endpoint}/rotate` | Wydanie nowego adresu URL, zwracanego raz, jak przy utworzeniu. Poprzedni adres natychmiast przestaje działać. |
| `DELETE` | `/extensions/{id}/webhook-endpoints/{endpoint}` | Usunięcie punktu końcowego (`204`). Ładunki, które już zachował, są nadal przetwarzane. |
| `GET`, `POST` | `/public/extension-webhooks/{token}` | Adres, pod który nadawca dostarcza webhook. Bez danych uwierzytelniających: komponent rozszerzenia sprawdza żądanie i wybiera odpowiedź, zwracaną bez zmian, z `Cache-Control: no-store`. Attricat odpowiada `404 not_found` dla nieznanego tokenu, `429 rate_limited` powyżej 600 żądań na minutę do punktu końcowego, `503 service_unavailable`, gdy rozszerzenie nie jest włączone z `webhooks.receive` lub nie deklaruje już webhooka, `413 payload_too_large` dla treści ponad limit webhooka i `500 internal_error`, gdy komponent zawiedzie. Zobacz [Odbieraj webhooki](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md#receive-webhooks). |

### Pakiety rozwiązań

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `POST` | `/solution-packs/inspect` | Sprawdza archiwum `application/zstd`. |
| `POST` | `/solution-packs/plans?prefix=…&blueprint_publication=draft\|publish[&include_sample_data=true]` | Tworzy plan. Treścią jest archiwum `application/zstd` albo `multipart/form-data` z częścią `archive` oraz częściami `blueprint_map` (`{key, code}`), `asset_map` (`{key, id}`) i `context_map` (`{key, code}`), które przypisują klucze pakietu do istniejących zasobów. |
| `GET` | `/solution-packs/plans/{id}` | Odczytuje plan. |
| `POST` | `/solution-packs/plans/{id}/apply` | Stosuje plan. |
| `GET` | `/solution-packs/applications[/{id}]` | Historia zastosowań. |
| `POST` | `/solution-packs/applications/{id}/abandon` | Trwale zatrzymuje niedokończone zastosowanie. Zobacz [Pakiety rozwiązań](/pl/builders/solution-packs/). |
| `GET`, `POST` | `/solution-packs/applications/{id}/checks` | Wykonania kontroli. |
| `GET` | `/solution-packs/applications/{id}/checks/{run_id}` | Jedno wykonanie kontroli. |
| `GET` | `/presentation-assets[/{id}[/content]]` | Zasoby prezentacyjne. |

### Dostawca tożsamości

`GET`, `PUT`, `PATCH` i `DELETE /workspace/identity-provider` zarządzają dostawcą OpenID Connect obszaru roboczego i wymagają `workspace.manage`. API operatora udostępnia te same operacje pod `/operator/workspaces/{id}/identity-provider`.

`PUT` przyjmuje `issuer`, `client_id`, `display_name` i `client_secret`. Sekret jest wymagany dla nowego dostawcy, wydawcy lub identyfikatora klienta i nie pojawia się w żadnej odpowiedzi. Pole `redirect_uri` w każdej odpowiedzi to adres do zarejestrowania u dostawcy.

Nowy dostawca jest niezweryfikowany i wyłączony. Można go włączyć przez `PATCH { "enabled": true }` dopiero po logowaniu testowym, a `PATCH { "password_sign_in": "owners" }` wymaga włączonego dostawcy. Zmiana adresu wydawcy lub identyfikatora klienta przywraca stan niezweryfikowany i wyłączony oraz logowanie hasłem dla wszystkich.

### API operatora

Te trasy obsługują całe wdrożenie, a nie jeden obszar roboczy, i istnieją tylko wtedy, gdy ustawiono sekret `operator_api_token`. Akceptują wyłącznie `Authorization: Bearer <token operatora>`: tokeny osobiste i sesje przeglądarki są odrzucane, a token operatora nie działa nigdzie indziej. Zablokuj `/api/operator` na serwerze proxy, tak aby dostęp miały tylko zaufane sieci.

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `PUT` | `/operator/workspaces/{id}` | Utwórz obszar roboczy z `name`, `login_identifier`, `owner_email` i opcjonalnego `owner_display_name` oraz zaproś jego właściciela. |
| `GET` | `/operator/workspaces` | Obszary robocze, od najstarszego. |
| `GET` | `/operator/workspaces/{id}` | Jeden obszar roboczy z `has_active_owner` i `owner_invitation_expires_at`. |
| `GET`, `PUT` | `/operator/workspaces/{id}/controls` | Odczytaj lub zastąp [ustawienia obszaru roboczego](#ustawienia-obszaru-roboczego). |
| `GET`, `PUT`, `DELETE` | `/operator/workspaces/{id}/sample-accounts` | Odczytaj, nadaj lub wycofaj [konta przykładowe](#demonstracyjne-obszary-robocze) demonstracyjnego obszaru roboczego. |
| `POST` | `/operator/accounts/erase` | `{"email"}`: usuwa konto osoby ze wszystkich obszarów roboczych na jej prośbę, tak jak opisuje [Usuwanie konta](/pl/operate/workspaces/#usuwanie-konta). Odpowiedź zawiera `billing_contact_workspaces`: obszary robocze, których kontaktem rozliczeniowym był ten adres. `404` dla adresu, którego nie ma konto żadnej osoby; `409 account_sole_owner`, dopóki konto jest jedynym właścicielem obszaru roboczego. |
| `POST` | `/operator/workspaces/{id}/demo-reset` | [Przywróć demonstracyjny obszar roboczy](#demonstracyjne-obszary-robocze) do stanu początkowego i ponownie zainstaluj jego pakiet rozwiązania. |
| `GET`, `PUT` | `/operator/workspaces/{id}/sign-in-domains` | Odczytaj lub zastąp `{"domains": [...]}`, czyli domeny e-mail, których logowanie jednokrotne zaczyna się w tym obszarze roboczym (najwyżej 50). Domeny są zamieniane na małe litery i deduplikowane; `422 invalid_sign_in_domain` dla wartości, która nie jest nazwą domeny, `409 sign_in_domain_taken`, gdy domenę ma inny obszar roboczy. |
| `DELETE` | `/operator/workspaces/{id}/members/{user_id}/two-step` | Usuń logowanie dwuetapowe członka, który stracił aplikację i kody odzyskiwania. Należy ono do konta, więc zmiana obejmuje każdy obszar roboczy, do którego konto należy. `404` dla osoby, która nie jest członkiem, `409 two_step_not_enabled`, gdy nie ma logowania dwuetapowego. |
| `POST` | `/operator/workspaces/{id}/owner-invitation` | Zastąp zaproszenie właściciela, opcjonalnie nowym `owner_email` lub `owner_display_name`, dopóki obszar roboczy nie ma aktywnego właściciela. W przeciwnym razie zwraca `409 workspace_owner_exists`. |
| `GET` | `/operator/workspaces/{id}/agent-usage` | Użycie agenta w obszarze roboczym w jednym miesiącu, tak jak podaje je `/workspace/agent-usage`, do rozliczeń. |
| `GET`, `PUT` | `/operator/workspaces/{id}/agent-budget` | Odczytaj lub ustaw miesięczny budżet tokenów agenta: `{"monthly_token_budget": 2000000}` albo `null`, aby go nie było. Pole jest wymagane. |
| `POST` | `/operator/workspaces/{id}/suspend` | Zawieś obszar roboczy. |
| `POST` | `/operator/workspaces/{id}/resume` | Wznów zawieszony obszar roboczy. |
| `DELETE` | `/operator/workspaces/{id}` | Rozpocznij usuwanie zawieszonego obszaru roboczego. Zwraca `202` z usuwaniem. |
| `GET` | `/operator/workspaces/{id}/deletion` | Postęp usuwania, także po jego zakończeniu. |
| `PUT` | `/operator/workspaces/{id}/billing-contact` | `{"email"}`: wskazuje osobę, która płaci za obszar roboczy, albo `null`, gdy nikt. Ta osoba nie może sama usunąć swojego konta, dopóki rozliczenia nie przejdą na kogoś innego. |
| `PUT` | `/operator/workspaces/{id}/usage-limits` | Ustaw `record_limit` i `file_bytes_limit` (w bajtach). Brakujący lub `null` limit oznacza brak limitu. |
| `GET` | `/operator/solution-packs/catalog` | [Pakiety rozwiązań](#instalacja-pakietów-rozwiązań), które oferuje wdrożenie. |
| `POST` | `/operator/workspaces/{id}/solution-pack-installs` | Zainstaluj pakiet z katalogu: `{"pack_id", "include_sample_data"}`. |
| `GET` | `/operator/workspaces/{id}/solution-pack-installs/{install_id}` | Postęp, wynik i błędy instalacji. |
| `POST` | `/operator/workspaces/{id}/solution-pack-installs/{install_id}/abandon` | Porzuć instalację, której nie da się dokończyć. |
| `GET`, `POST` | `/operator/workspaces/{id}/exports` | Lista lub rozpoczęcie [eksportów obszaru roboczego](/pl/operate/workspaces/#eksport-obszaru-roboczego), także gdy jest zawieszony. |
| `GET` | `/operator/workspaces/{id}/exports/{export_id}`, `…/download` | Postęp jednego eksportu; pobranie archiwum, gdy jest `ready`. |

UUID obszaru roboczego generujesz samodzielnie, dzięki czemu ponowienie jest bezpieczne: `201` oznacza utworzenie, `200` oznacza, że identyczne wcześniejsze żądanie obowiązuje, a niedokończone kroki zostały dokończone, a `409 workspace_conflict` oznacza, że identyfikator istnieje z innymi wartościami. `409 login_identifier_taken` oznacza, że identyfikator logowania należy do innego obszaru roboczego. Attricat nie sprawdza, czy domena identyfikatora należy do Ciebie, a identyfikatora nie można zmienić, więc najpierw zweryfikuj własność domeny.

Każda odpowiedź z obszarem roboczym zawiera `usage`, to samo, co `GET /workspace/usage` zwraca administratorom obszaru roboczego: dla `records` i `files` (w bajtach) pola `used`, `limit`, `allowed`, `state` (`ok`, `warning`, `over_limit` lub `blocked`), `exceeded_at` i `grace_ends_at`. Po pierwszym przekroczeniu limitu obszar roboczy może przez 30 dni wykorzystać o 10% więcej; potem tworzenie rekordów kończy się błędem `409 record_limit_reached`, a przesyłanie plików błędem `409 file_storage_limit_reached`. Attricat nigdy sam nie zmienia limitu.

Nowy obszar roboczy nie ma właściciela, dopóki ktoś nie przyjmie zaproszenia ważnego przez siedem dni, a samo wskazanie niczego wcześniej nie przyznaje. Jeśli wysłanie wiadomości się nie powiedzie, zaproszenie zostaje wycofane, a odpowiedź to `502 invitation_delivery_failed`, więc powtórz żądanie.

Bez budżetu, czyli domyślnie, użycie agenta nie jest ograniczone. Z budżetem nowe prośby do agenta są odrzucane z `409 agent_token_budget_reached`, gdy tokeny wejściowe i wyjściowe z bieżącego miesiąca go osiągną, a rozpoczęte prace są kończone. Zobacz [użycie agenta](/pl/guides/agents/#użycie).

Każda odpowiedź z obszarem roboczym ma `state`: `active`, `suspended` lub `deleting`, oraz `suspended_at`. Co oznacza każdy stan, opisuje sekcja [Zawieszanie i usuwanie obszaru roboczego](/pl/operate/workspaces/#zawieszanie-i-usuwanie-obszaru-roboczego). Odpowiedź z usuwaniem ma `workspace_id`, `phase` (`rows`, `objects`, a na końcu `completed`), `requested_by`, `requested_at`, `completed_at`, `rows_deleted`, `objects_deleted`, `objects_remaining`, `users_deleted`, `attempts`, `last_error_code` i `last_error_at`.

#### Instalacja pakietów rozwiązań

Operator może przygotować nowy obszar roboczy [pakietem rozwiązania](/pl/builders/solution-packs/), na przykład wybranym przez klienta przy rejestracji. Instaluje tylko pakiety oferowane przez wdrożenie: sprawdzone archiwa w katalogu wskazanym przez `SOLUTION_PACK_CATALOG_DIR`, wymienione w znajdującym się tam pliku `catalog.json`:

```json
{
  "format_version": 1,
  "solution_packs": [
    { "archive": "example-1.2.0.tar.zst", "prefix": "example", "names": { "en": "Example", "pl": "Przykład" } }
  ]
}
```

`prefix` to prefiks planu dla kodów tworzonych przez pakiet. Katalog jest sprawdzany przy uruchamianiu, a nieprawidłowy je zatrzymuje. `GET /operator/solution-packs/catalog` podaje dla każdego pakietu `id`, `version`, `names`, informację, czy ma `sample_data`, `archive_sha256` oraz `prerequisites`: pakiety (`id` i zakres wersji semver w `version`), które muszą już być zastosowane w obszarze roboczym. Obszar roboczy przyjmuje jedną instalację, więc pakietu z wymaganiami nie da się zainstalować w ten sposób; instalacja zostaje odrzucona z konfliktem `prerequisite_missing`. Nie oferuj takich pakietów przy rejestracji.

`POST /operator/workspaces/{id}/solution-pack-installs` planuje pakiet z prefiksem z katalogu i opublikowanymi Schematami, instaluje potrzebne rozszerzenia, rozpoczyna stosowanie i zwraca `201`; pozostałe kroki wykonują się w tle. Odpytuj `GET .../solution-pack-installs/{install_id}`, dopóki `state` ma wartość `running`: odpowiedź podaje `steps` (`total`, `completed`, `failed`, `pending`), nieudane kroki w `errors` oraz diagnostykę zastosowania. Identyfikator instalacji to identyfikator zastosowania pakietu w obszarze roboczym.

Obszar roboczy przyjmuje jedną instalację. Powtórzenie żądania z tym samym pakietem i tym samym wyborem danych przykładowych zwraca tę samą instalację z `200` i wznawia ją, jeśli się zatrzymała. W pozostałych przypadkach żądanie jest odrzucane z `422 solution_pack_not_in_catalog`, `409 solution_pack_install_conflict` (obszar roboczy ma już pakiet albo ten sam z innym wyborem danych przykładowych), `409 solution_pack_install_blocked` (plan ma konflikty lub niespełnione wymagania rozszerzeń, wymienione w `details.findings`) albo `403 workspace_suspended`. `POST .../abandon` porzuca instalację, która się nie zakończyła; to, co utworzyła, zostaje, a można rozpocząć nową instalację.

Instalacje działają jako operator, bo obszar roboczy może jeszcze nie mieć właściciela: dziennik audytu pokazuje zdarzenia `solution_pack.operator_install` bez użytkownika i z `metadata.actor` ustawionym na `operator`. Zapisane wyszukiwania z pakietu potrzebują jednak właściciela, tak jak należałyby do administratora, który zastosował pakiet: otrzymuje je najdłużej aktywny właściciel obszaru roboczego, a zanim ktokolwiek przyjmie zaproszenie właściciela, osoba zaproszona. Są udostępnione całemu obszarowi roboczemu, a ich właściciel może je edytować i usuwać. Jeśli nowe zaproszenie właściciela wskaże kogoś innego, zanim pierwszy właściciel dołączy, wyszukiwania przechodzą na nową osobę zaproszoną.

#### Eksporty obszaru roboczego

Trasy eksportu działają dla każdego obszaru roboczego, który nie jest usuwany, także zawieszonego, a jego członkowie pozostają wtedy odrzucani. Aby przekazać dane zamkniętego obszaru roboczego: zawieś go, wyślij `POST .../exports`, sprawdzaj eksport, aż jego `status` będzie `ready`, pobierz go i dopiero wtedy usuń obszar roboczy. Eksporty operatora mają `requested_by: "operator"` i pojawiają się w dzienniku audytu obszaru roboczego jako `workspace.export.start` i `workspace.export.download`.

#### Ustawienia obszaru roboczego

`GET /operator/workspaces/{id}/controls` zwraca `{"extension_allowlist", "agents_enabled", "demo"}`. Nowy obszar roboczy ma `{"extension_allowlist": null, "agents_enabled": true, "demo": false}`, co działa dokładnie jak instalacja we własnej infrastrukturze. `PUT` przyjmuje wszystkie pola i zastępuje je wszystkie.

- `extension_allowlist` to `null`, gdy listy nie ma, albo do 500 identyfikatorów rozszerzeń; pusta lista nie dopuszcza żadnego. W obszarze roboczym nie można zainstalować, przesłać, zaktualizować ani włączyć rozszerzenia spoza listy (`403 extension_not_allowed`). Zainstalowane rozszerzenie usunięte z listy przestaje działać, ale zachowuje ustawienia, uprawnienia i dane, i znów działa po powrocie na listę.
- `agents_enabled: false` wyłącza agentów: każda trasa `/agent` zwraca `403 agents_disabled`, zakolejkowane przebiegi kończą się błędem zamiast się rozpocząć, a aplikacja internetowa ukrywa agentów. Rozmowy są zachowane.
- `demo: true` czyni obszar roboczy [publicznym demo](#demonstracyjne-obszary-robocze). Inne obszary robocze działają bez zmian.

Zmiany pojawiają się w dzienniku audytu obszaru roboczego jako `workspace.controls.update`.

#### Demonstracyjne obszary robocze

Publiczne demo może być jednym z obszarów roboczych wspólnej instalacji. Odwiedzający logują się na konta przykładowe, których hasło pokazuje strona logowania, dlatego demo odrzuca to, co pozwoliłoby jednemu odwiedzającemu zablokować innych, wysłać e-mail albo uruchomić kod na serwerze.

W demonstracyjnym obszarze roboczym te żądania zwracają `403 disabled_in_demo`: instalowanie, przesyłanie i aktualizowanie rozszerzeń, dodawanie rejestrów rozszerzeń, instalowanie, stosowanie i cofanie pakietów rozwiązań, zmiany członków, przypisań ról, właściciela i zaproszeń, tworzenie użytkowników, ustawienia i łączenie logowania jednokrotnego, wymóg logowania dwuetapowego oraz zmiana hasła lub logowania dwuetapowego. Jego strona logowania nie oferuje logowania jednokrotnego, aplikacja internetowa ukrywa Rozwiązania, a agent może tylko czytać.

Hasła i logowanie dwuetapowe należą do konta, a nie do obszaru roboczego. Dla *konta demonstracyjnego* są odrzucane wszędzie: to konto przykładowe albo konto, którego wszystkie obszary robocze są demonstracyjne. Reset hasła konta demonstracyjnego odpowiada jak każdy inny, ale nie wysyła e-maila. Osoba, która jest też członkiem zwykłego obszaru roboczego, zmienia je stamtąd.

`PUT /operator/workspaces/{id}/sample-accounts` nadaje demonstracyjnemu obszarowi roboczemu konta `viewer@<identyfikator>`, `editor@<identyfikator>` i `admin@<identyfikator>` z odpowiednią rolą wbudowaną, gdzie `<identyfikator>` to identyfikator logowania obszaru roboczego. Wyślij `{"password": "..."}` albo `{}`, aby hasło zostało wygenerowane; odpowiedź wymienia konta i hasło, a `GET` odczytuje je ponownie. Strona logowania `/login/<identyfikator>` oferuje je wtedy z wybranym kontem edytora. Strona logowania żadnego innego obszaru roboczego ich nie pokazuje. Konto przykładowe nie może być członkiem innego obszaru roboczego: żądanie zwraca `409 sample_account_taken`, gdy adres należy do kogoś w innym obszarze roboczym, a konto przykładowe nie może przyjąć zaproszenia do innego obszaru roboczego. `DELETE` wycofuje konta. Trybu demonstracyjnego nie można wyłączyć, dopóki obszar roboczy ma konta przykładowe (`409 demo_sample_accounts_exist`).

`POST /operator/workspaces/{id}/demo-reset` przywraca demonstracyjny obszar roboczy do stanu początkowego, na przykład z zadania uruchamianego cyklicznie. Treść to `{"solution_pack": {"pack_id", "include_sample_data"}}` z pakietem z katalogu albo `{"solution_pack": null}` dla pustego obszaru roboczego. Żądanie usuwa katalog tak jak [reset katalogu](/pl/builders/solution-packs/#zacznij-od-nowa), razem ze wszystkimi rozmowami z agentem, unieważnia tokeny API kont przykładowych i czyści ich nazwy, preferencje i awatary, a potem ponownie instaluje pakiet jak [wyżej](#instalacja-pakietów-rozwiązań). Odpytuj zwrócone `solution_pack_install`, aż instalacja się zakończy. Role, zespoły, zainstalowane rozszerzenia i ustawienia obszaru roboczego spoza katalogu zostają. Reset w czasie, gdy poprzednia instalacja wciąż trwa, zwraca `409 solution_pack_install_running`, a obszar roboczy, który nie jest demonstracyjny, zwraca `409 workspace_not_demo`.

Przełącznik całego wdrożenia `ATTRICAT_DEMO_MODE` stosuje te same zasady do każdego obszaru roboczego i wyłącza API operatora.

### Stan i operacje

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET` | `/health`, `/health/live`, `/health/ready` | Sondy. |
| `GET` | `/system/health` | Uruchomiona wersja API, gałąź i commit źródła (`data_health.read`). |
| `GET` | `/metrics` | Metryki Prometheus (`Authorization: Bearer`, sekret `api_metrics_token`). |
| `GET` | `/export-status` | Liczby rekordów według rozszerzenia, połączenia i stanu eksportu oraz włączone miejsca docelowe eksportu (`data_health.read`). |
| `GET` | `/data-health/summary`, `/blueprints`, `/freshness`, `/completeness`, `/contexts`, `/relationships`, `/storage`, `/background-processing` | Stan danych. `summary` i `blueprints` przyjmują `stale_after_days`. Wymaga `data_health.read`. |
| `POST` | `/data-health/refresh` | Czyści bufor stanu danych. |
| `GET` | `/event-deliveries/dead-letters` | Nieudane dostarczenia zdarzeń. Wymaga `roles.manage`. |
| `POST` | `/event-deliveries/{consumer_id}/{event_id}/replay` | Ponawia jedno dostarczenie. Wymaga `roles.manage`. |

Uprawnienia wymagane w poszczególnych obszarach opisuje [dokumentacja uprawnień](/pl/reference/permissions/).
