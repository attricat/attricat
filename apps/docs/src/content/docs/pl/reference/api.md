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
- Każda lista jest obiektem z polem `items`. Lista zwracana stronami ma też `next_cursor`: aby pobrać kolejną stronę, odeślij go w parametrze zapytania `cursor`, aż będzie równy `null`. Tam, gdzie można wybrać rozmiar strony, służy do tego parametr `limit`. Traktuj kursor jako nieprzejrzysty i używaj go tylko z listą i filtrami, z których pochodzi.
- Żądanie, które tworzy zasób, odpowiada kodem `201` i tym zasobem, a żądanie, które uruchamia pracę w tle, kodem `202` i uruchomieniem, które można śledzić.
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
| `extension_not_allowed` | 403 | [Lista dozwolonych rozszerzeń](/reference/api-operations/operations/put_operator_workspaces_workspace_id_controls/) obszaru roboczego nie obejmuje tego rozszerzenia. `details.extension_id` je wskazuje. |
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
| `context_move_too_large` | 422 | Obszar roboczy ma więcej rekordów, niż można sprawdzić przy przenoszeniu kontekstu. `details.max` to limit. |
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
| `bulk_publish_too_large` | 422 | Rewizja schematu ma więcej rekordów, niż można opublikować jednym żądaniem. `details.max` to limit. |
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

[Opis operacji](/reference/api-operations/) wymienia każdą trasę wraz z jej przeznaczeniem, parametrami, treścią żądania, odpowiedziami i wymaganymi uprawnieniami. Jest generowany z samego API i dostępny tylko po angielsku.

| Obszar | Zakres |
| --- | --- |
| [Schematy](/reference/api-operations/operations/tags/blueprints/) | Schematy, rewizje, liczniki, migracje rekordów i atrybuty wielokrotnego użytku. |
| [Rekordy](/reference/api-operations/operations/tags/records/) | Rekordy z wartościami, relacjami, historią, statusami i komentarzami oraz zmiany wsadowe. |
| [Wyszukiwanie i CSV](/reference/api-operations/operations/tags/search-and-csv/) | Wyszukiwanie rekordów, fasety, zapisane wyszukiwania oraz import i eksport CSV. |
| [Pliki](/reference/api-operations/operations/tags/files/) | Przesyłanie, pobieranie i blokady retencji. |
| [Konteksty i publikacja](/reference/api-operations/operations/tags/contexts-and-publication/) | Konteksty, kanały publikacji i publikowanie rekordów. |
| [Reguły](/reference/api-operations/operations/tags/rules/) | Reguły, ich uruchomienia i ustalenia. |
| [Przepływy pracy](/reference/api-operations/operations/tags/workflows/) | Przepływy pracy, ich rewizje i uruchomienia. |
| [Agenci](/reference/api-operations/operations/tags/agents/) | Rozmowy z agentem, uruchomienia i zatwierdzenia. |
| [Powiadomienia](/reference/api-operations/operations/tags/notifications/) | Twoja skrzynka odbiorcza. |
| [Tłumaczenia](/reference/api-operations/operations/tags/translations/) | Leksykon tłumaczący etykiety. |
| [Rozszerzenia](/reference/api-operations/operations/tags/extensions/) | Rejestry, zainstalowane rozszerzenia, uprawnienia, konfiguracja, sekrety i webhooki. |
| [Uruchomienia i eksporty rozszerzeń](/reference/api-operations/operations/tags/extension-runs-and-exports/) | Operacje, uruchomienia, harmonogramy, połączenia i stan eksportu. |
| [Pakiety rozwiązań](/reference/api-operations/operations/tags/solution-packs/) | Sprawdzanie, planowanie, stosowanie, kontrola i cofanie pakietów. |
| [Logowanie i konto](/reference/api-operations/operations/tags/sign-in-and-account/) | Sesje, logowanie dwuetapowe, logowanie jednokrotne, osobiste tokeny API i preferencje. |
| [Obszar roboczy i dostęp](/reference/api-operations/operations/tags/workspace-and-access/) | Członkowie, role, zespoły, zaproszenia, ustawienia, dostawca tożsamości, wykorzystanie i eksporty. |
| [Stan i operacje](/reference/api-operations/operations/tags/health-and-operations/) | Stan danych, uruchomiona wersja i nieudane dostarczenia zdarzeń. |
| [Aplikacja internetowa i narzędzia deweloperskie](/reference/api-operations/operations/tags/web-app-and-development/) | To, co aplikacja internetowa wczytuje, aby się wyświetlić, oraz narzędzia do tworzenia rozszerzeń. Nie obejmuje ich [obietnica zgodności](/pl/reference/compatibility/). |
| [Operator](/reference/api-operations/operations/tags/operator/) | Prowadzenie wdrożenia: obszary robocze, ich ustawienia, limity, instalacje i eksporty. |

Uprawnienia wymagane w poszczególnych obszarach opisuje [dokumentacja uprawnień](/pl/reference/permissions/).

## Tagi systemowe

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

## API operatora

Te trasy obsługują całe wdrożenie, a nie jeden obszar roboczy, i istnieją tylko wtedy, gdy ustawiono sekret `operator_api_token`. Akceptują wyłącznie `Authorization: Bearer <token operatora>`: tokeny osobiste i sesje przeglądarki są odrzucane, a token operatora nie działa nigdzie indziej. Zablokuj `/api/operator` na serwerze proxy, tak aby dostęp miały tylko zaufane sieci.

Trasy opisuje obszar [Operator](/reference/api-operations/operations/tags/operator/) opisu operacji.

### Instalacja pakietów rozwiązań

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

Instalację opisuje operacja [`POST /operator/workspaces/{workspace_id}/solution-pack-installs`](/reference/api-operations/operations/post_operator_workspaces_workspace_id_solution_pack_installs/).

### Demonstracyjne obszary robocze

Publiczne demo może być jednym z obszarów roboczych wspólnej instalacji. Odwiedzający logują się na konta przykładowe, których hasło pokazuje strona logowania, dlatego demo odrzuca to, co pozwoliłoby jednemu odwiedzającemu zablokować innych, wysłać e-mail albo uruchomić kod na serwerze.

W demonstracyjnym obszarze roboczym te żądania zwracają `403 disabled_in_demo`: instalowanie, przesyłanie i aktualizowanie rozszerzeń, dodawanie rejestrów rozszerzeń, instalowanie, stosowanie i cofanie pakietów rozwiązań, zmiany członków, przypisań ról, właściciela i zaproszeń, tworzenie użytkowników, ustawienia i łączenie logowania jednokrotnego, wymóg logowania dwuetapowego oraz zmiana hasła lub logowania dwuetapowego. Jego strona logowania nie oferuje logowania jednokrotnego, aplikacja internetowa ukrywa Rozwiązania, a agent może tylko czytać.

Hasła i logowanie dwuetapowe należą do konta, a nie do obszaru roboczego. Dla *konta demonstracyjnego* są odrzucane wszędzie: to konto przykładowe albo konto, którego wszystkie obszary robocze są demonstracyjne. Reset hasła konta demonstracyjnego odpowiada jak każdy inny, ale nie wysyła e-maila. Osoba, która jest też członkiem zwykłego obszaru roboczego, zmienia je stamtąd.

Konta przykładowe nadaje operacja [`PUT /operator/workspaces/{workspace_id}/sample-accounts`](/reference/api-operations/operations/put_operator_workspaces_workspace_id_sample_accounts/), a stan początkowy przywraca [`POST /operator/workspaces/{workspace_id}/demo-reset`](/reference/api-operations/operations/post_operator_workspaces_workspace_id_demo_reset/). Obszar roboczy staje się demonstracyjny przez swoje [ustawienia](/reference/api-operations/operations/put_operator_workspaces_workspace_id_controls/).

Przełącznik całego wdrożenia `ATTRICAT_DEMO_MODE` stosuje te same zasady do każdego obszaru roboczego i wyłącza API operatora.

## Sondy i metryki

Te ścieżki odpowiadają poza `/api` i nie należą do opisu operacji.

| Metoda | Ścieżka | Opis |
| --- | --- | --- |
| `GET` | `/health`, `/health/live`, `/health/ready` | Sondy. |
| `GET` | `/metrics` | Metryki Prometheus (`Authorization: Bearer`, sekret `api_metrics_token`). |
