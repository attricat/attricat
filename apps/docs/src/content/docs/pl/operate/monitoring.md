---
title: Monitorowanie
description: Obserwuj stan danych katalogu, kolejki w tle, metryki, ślady i nieudane dostarczenia zdarzeń.
---

## Stan danych

**Zarządzanie → Stan danych** podsumowuje stan katalogu:

- **Karty podsumowania**: nieaktualne rekordy, aktywne rekordy, zaległe rekordy oraz relacje wskazujące na usunięte rekordy.
- **Pamięć masowa**: rozmiar każdej tabeli i łączny.
- **Stan schematów**: dla każdego schematu liczba rekordów, liczba rekordów nieaktualnych lub zaległych oraz najstarsza aktualizacja.
- **Rozkład świeżości**: jak dawno aktualizowano wartości.
- **Kompletność domyślna**: ile rekordów ma w kontekście domyślnym każde pole wymagane przez schemat.
- **Pokrycie kontekstów**: ile rekordów ma własne wartości w każdym kontekście.
- **Integralność relacji**: powiązania, których cel został usunięty.

**Nieaktualne po** określa, co jest uznawane za zaległe, od 1 do 3650 dni (domyślnie 90). Wyniki są domyślnie buforowane przez pięć minut (`DATA_HEALTH_CACHE_TTL_SECONDS`); **Odśwież** czyści bufor.

Gdy rozszerzenie eksportuje rekordy, karta **Eksporty** pokazuje, ile rekordów każde miejsce docelowe odrzuciło, ile ma stan niepewny, a ile jest ponawianych, obok liczby zsynchronizowanych. Aby zobaczyć te rekordy i ponowić ich eksport, otwórz stronę rozszerzenia w **Zarządzanie → Rozszerzenia**; zobacz [Stan eksportu](/pl/builders/extensions/#stan-eksportu).

Rozszerzenia mogą dodawać karty do tej strony.

## Przetwarzanie w tle

**Zarządzanie → Przetwarzanie w tle** pokazuje kolejkę zadań API dla każdego typu zadania: zadania w kolejce, uruchomione, nieudane, wygasłe dzierżawy oraz czas oczekiwania najstarszego zadania gotowego do uruchomienia. Strona odświeża się co 30 sekund.

- **W kolejce** obejmuje ponowne próby zaplanowane na później.
- **Wygasłe dzierżawy** to zadania, których proces roboczy przestał odpowiadać; przejmuje je inny proces roboczy.
- **Nieudane** to martwe wiadomości (dead letters), które wymagają uwagi.

Przetwarzanie plików ma własną kolejkę i nie jest tu pokazywane; obserwuj je przez metryki.

## Metryki

Oba procesy udostępniają metryki Prometheus. Trzymaj je w sieci prywatnej.

| Proces | Punkt końcowy | Dostęp |
| --- | --- | --- |
| API | `GET /api/metrics` | `Authorization: Bearer <token>`, sekret `api_metrics_token`. Metryki obejmują wszystkie obszary robocze, więc sesje i tokeny osobiste są odrzucane. Bez sekretu punkt końcowy pozostaje zamknięty. |
| Proces roboczy plików | `GET /metrics` na nasłuchu operacyjnym (port 3001) | `Authorization: Bearer <token>`, sekret `file_worker_metrics_token`. |

Etykiety mają ograniczony zbiór wartości: trasy są raportowane jako szablony, a nazwa pliku, identyfikator ani URL nigdy nie są etykietą. Rozszerzenia są oznaczane identyfikatorem rozszerzenia, który mogą podać tylko zainstalowane rozszerzenia. Jedynymi seriami z etykietą obszaru roboczego są `attricat_event_delivery_queue_depth` i `attricat_record_mutations_total` (`workspace_id`).

Czasy (`_seconds`), rozmiary (`_bytes`), paliwo rozszerzeń i liczby zapytań do bazy danych są histogramami z przedziałami, więc Prometheus może je sumować między replikami i wyliczać dowolny percentyl.

Przydatne serie:

| Seria | Na co zwracać uwagę |
| --- | --- |
| `attricat_database_ready`, `attricat_file_worker_database_ready`, `attricat_object_store_ready` | Zero przez dwa interwały sondy. Ustawia je każde wywołanie `/health/ready`, na przykład kontrola stanu kontenera. |
| `attricat_task_queue_depth`, `attricat_task_queue_oldest_age_seconds`, `attricat_task_queue_retries` | Rosnąca głębokość, stare zadania, jakiekolwiek martwe wiadomości. |
| `attricat_file_worker_queue_depth`, `attricat_file_worker_oldest_age_seconds`, `attricat_file_worker_retries` | To samo dla przetwarzania plików. |
| `attricat_file_worker_jobs_failed_total` | Wzrosty. |
| `attricat_file_scanner_ready`, `attricat_file_malware_scan_pending`, `attricat_file_malware_scan_oldest_age_seconds` | Przy włączonym skanowaniu antywirusowym: skaner, który pozostaje na zerze, i pliki czekające dłużej, niż trwa skanowanie. |
| `attricat_file_malware_scans_total{outcome}` | Wykrycia `infected`; skanowania `unavailable` lub `timed_out`, które czekają i są ponawiane. |
| `attricat_event_delivery_queue_depth{workspace_id,consumer,status}` | Rosnące `pending`, jakiekolwiek `dead_letter`. |
| `attricat_event_deliveries_total{outcome}` | Wzrosty `dead_letter`. |
| `attricat_extension_operation_runs{extension,status}`, `attricat_extension_operation_oldest_age_seconds{extension,status}` | Zablokowane operacje rozszerzeń, jakiekolwiek `dead_letter`. Martwe wiadomości są liczone tylko, dopóki można je ponowić, czyli przez 30 dni. |
| `attricat_extension_invocations_total{extension,hook,outcome}` | Rosnący udział wywołań obsługi zdarzeń zakończonych `failed` lub `exhausted`. Wywołania `retrying` zostaną ponowione później. |
| `attricat_extension_component_duration_seconds{extension,hook,outcome}`, `attricat_extension_component_fuel_consumed{extension,hook}`, `attricat_extension_component_memory_bytes{extension,hook}` | Czas, paliwo i szczytowa pamięć każdego wywołania kodu rozszerzenia, według `hook`: `event`, `command`, `form_assist`, `field_notes`, `export_preview`, `operation` lub `webhook_receive`. Wartości zbliżające się do limitów rozszerzenia. |
| `attricat_extension_component_terminations_total{extension,hook,reason}` | Każdy wzrost. `fuel_exhausted`, `memory_limit` i `timeout` oznaczają, że rozszerzenie osiągnęło limit; `trap` oznacza awarię jego kodu. |
| `attricat_extension_frame_failures_total{extension,contribution,kind}` | Strony i panele rozszerzeń, które w czyjejś przeglądarce nie uruchomiły się (`start_failed`) albo przestały działać i zostały puste (`stopped_working`). |
| `attricat_extension_host_calls_total{extension,hook,operation,outcome}` | `denied`: rozszerzenie poprosiło o coś, na co nie pozwalają przyznane mu uprawnienia. |
| `attricat_extension_network_requests_total{extension,hook,outcome}`, `attricat_extension_network_duration_seconds` | Wyniki `unreachable`, `throttled` lub `rate_limited` żądań wychodzących rozszerzenia. |
| `attricat_extension_webhook_requests_total{outcome}` | Rosnące `failed` (rozszerzenie nie zdołało odpowiedzieć), `unavailable` (rozszerzenie jest wyłączone lub nie ma uprawnienia) lub `unknown_endpoint` (nadawca używa usuniętego albo zmienionego adresu URL). Pozostałe wyniki to `too_large`, `rate_limited`, `answered`, `kept` i `duplicate`. |
| `attricat_file_uploads_total`, `attricat_file_downloads_total`, `attricat_object_store_operations_total` | Wyniki z błędem. |
| `attricat_retention_cleanup_total{family,outcome}` | `failed`. Powtarzające się `budget_exhausted` dla danej rodziny (`family`) oznacza, że każde wykonanie czyszczenia kończy się, zanim usunie wszystkie stare dane tego rodzaju; zwiększ `RETENTION_SWEEP_BUDGET_SECONDS`. Zaległość `domain_events`, która nie maleje, zwykle oznacza martwą wiadomość (dead letter) w dostarczeniach lub zatrzymanego odbiorcę. `attricat_retention_rows_purged_total{family}` zlicza usunięte wiersze. |
| `attricat_upload_cleanup_total{outcome}` | `failed`. Nieudane usunięcia porzuconych przesłanych plików są ponawiane. |
| `attricat_query_cache_requests_total{namespace,outcome}` | Malejący udział `hit` i `remote_hit` względem `miss`. |
| `attricat_query_cache_redis_connected` | `0` na którejkolwiek replice: utraciła połączenie z Redis i do jego odnowienia buforuje tylko w pamięci. |
| `attricat_query_cache_redis_circuit_opened_total` | Wzrosty: Redis jest połączony, ale stale przekracza limit czasu lub gubi polecenia, więc repliki co jakiś czas pomijają go na kilka sekund. |
| `attricat_db_round_trips_per_operation{scope}` | Rosnąca liczba zapytań do bazy danych na trasę żądania, rodzaj zadania lub pętlę w tle. |
| `attricat_db_round_trips_total{scope}` | Rosnące tempo dla `unscoped` albo pętla w tle, której tempo rośnie, gdy katalog jest bezczynny. |
| `attricat_db_pool_connections{process,pool,state}`, `attricat_db_pool_max_connections{process,pool}` | `in_use` blisko maksimum: żądania czekają na połączenie z bazą danych. Zwiększ `DATABASE_REQUEST_POOL_CONNECTIONS`, `DATABASE_TASK_POOL_CONNECTIONS` lub `DATABASE_DISPATCHER_POOL_CONNECTIONS` albo poszukaj wolnych zapytań. |
| `attricat_db_pool_acquire_seconds{process}` | Rosnący czas uzyskania połączenia. |
| `attricat_auth_sign_ins_total{method,outcome}` | Seria `invalid_credentials`, która może oznaczać zgadywanie haseł. Pozostałe wyniki to `succeeded`, `rate_limited`, `not_permitted`, `expired` i `error`. |
| `attricat_rate_limited_requests_total{limiter}` | Żądania odrzucone przez limity `login`, `workspace_discovery`, `oidc_start` lub `password_reset`. |
| `attricat_record_mutations_total{workspace_id,operation}` | Rekordy `created`, `duplicated`, `updated`, `deleted`, `migrated` lub `restored`, liczone po zapisaniu. Pokazuje, ile zmienia się w każdym obszarze roboczym. |
| `process_cpu_seconds_total`, `process_resident_memory_bytes`, `process_open_fds`, `process_max_fds`, `process_threads` | Standardowe serie procesu Prometheusa dla każdej repliki API i procesu roboczego plików. Pamięć, która rośnie i się nie stabilizuje, albo liczba otwartych plików bliska limitu. |
| `attricat_temp_dir_free_bytes`, `attricat_temp_dir_size_bytes` | Wolne i całkowite miejsce w systemie plików katalogu tymczasowego (`TMPDIR`), w którym przesyłane pliki i artefakty rozszerzeń czekają, zanim trafią do magazynu obiektów. Gdy miejsce się skończy, przesyłanie plików się nie udaje. |
| `attricat_database_size_bytes` | Rozmiar bazy danych raportowany przez API. Porównuj jego wzrost z dyskiem, na którym PostgreSQL ją przechowuje. |

Serie zasobów są odświeżane co 15 sekund, a wskaźnik dostarczania zdarzeń co pięć sekund. Dla każdego odbiorcy, który ma dostarczenia w obszarze roboczym, raportowane są wszystkie cztery statusy, a statusy bez dostarczeń mają wartość `0`.

Każda trasa żądania, rodzaj zadania i pętla w tle to osobny `scope` liczby zapytań. Aby zapisywać tę liczbę w logu dla każdej operacji, ustaw `RUST_LOG=attricat_repository::round_trips=debug`.

## Grafana

Katalog `deploy/monitoring` w repozytorium zawiera wszystko, czego potrzeba do obserwowania Attricat w Grafanie:

| Plik | Co zawiera |
| --- | --- |
| `prometheus.example.yml` | Zadania pobierania metryk z API i procesu roboczego plików, z ich tokenami. Pulpit i alerty oczekują nazw zadań `attricat-api` i `attricat-file-worker`. |
| `attricat-alerts.yml` | Reguły alertów. `severity: page` dla awarii i wszystkiego, co nie powiodło się na stałe; `severity: warning` dla zatrzymanych kolejek, wyczerpanej puli połączeń, serii nieudanych logowań, rozszerzeń, które zawodzą, oraz małej ilości wolnej pamięci, obciążonych procesorów i zapełniających się dysków. Katalog tymczasowy lub dysk hosta z mniej niż 10% wolnego miejsca wywołuje `page`, podobnie jak nieudane sprawdzenie stanu z zewnątrz i wdrożenie, które przestaje raportować. `attricat-alerts.test.yml` testuje je poleceniem `promtool test rules`. |
| `grafana-dashboard.json` | Pulpit z kafelkami przeglądu i wierszami dla HTTP, bazy danych, pracy w tle, rozszerzeń, logowań i użycia, pamięci podręcznej i magazynu plików oraz logów. Ma też wiersz zasobów: procesor, pamięć, otwarte pliki i miejsce tymczasowe każdego procesu, rozmiar bazy danych oraz, z eksporterami opisanymi niżej, procesor, pamięć i dyski każdego hosta i kontenera. Wiersz logów wymaga Loki i opisanej niżej konfiguracji Alloy: błędy według usługi i trasy, wyjątki w przeglądarce oraz wszystkie wiersze jednego żądania, wyszukiwane w polu identyfikatora żądania. Można go filtrować według instancji, hosta i rozszerzenia. |
| `compose.exporters.yml` | `node_exporter` dla procesora, pamięci i dysków hosta oraz cAdvisor dla procesora i pamięci każdego kontenera, także PostgreSQL i Redis. Oba dołączają do sieci `attricat_default` i nie publikują portów. |
| `alloy.example.alloy`, `compose.alloy.yml` | Grafana Alloy: zbiera logi kontenerów Attricat do Loki, przekazuje ślady API do Tempo i uruchamia odbiornik Faro dla aplikacji webowej. Konfigurowany przez `LOKI_PUSH_URL`, `TEMPO_OTLP_ENDPOINT` i `FARO_ALLOWED_ORIGIN`. |
| `alloy.central.alloy`, `compose.alloy-central.yml` | Grafana Alloy dla wdrożenia, które raportuje do centralnego serwera monitorowania: pobiera metryki z API, procesu roboczego plików i eksporterów oraz wysyła tam metryki, logi i ślady z uwierzytelnianiem basic. Zobacz [Centralny serwer monitorowania](#centralny-serwer-monitorowania). |
| `blackbox.yml` | Moduł `blackbox_exporter`, który sprawdza publiczny `/health/ready` wdrożenia z zewnątrz, wraz z zadaniem `attricat-probe` w `prometheus.example.yml`. |

1. Przekaż Prometheusowi oba tokeny metryk jako pliki, dodaj zadania pobierania z `prometheus.example.yml` z własnymi celami i załaduj `attricat-alerts.yml` jako plik reguł. Kieruj alerty przez Alertmanager lub Grafana Alerting.
2. Aby mieć dane hostów i kontenerów, po uruchomieniu Attricat wykonaj na każdym hoście `docker compose -f deploy/monitoring/compose.exporters.yml up -d` i zostaw zadania pobierania `node` i `cadvisor`. Jeśli Twoja platforma już uruchamia `node_exporter` i cAdvisor, pobieraj metryki z nich.
3. Dla logów i śladów ustaw `ATTRICAT_LOG_FORMAT=json` i `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://alloy:4317`, a następnie uruchom Alloy na każdym hoście poleceniem `LOKI_PUSH_URL=… TEMPO_OTLP_ENDPOINT=… FARO_ALLOWED_ORIGIN=… docker compose -f deploy/monitoring/compose.alloy.yml up -d`. Zbiera on kontenery projektu Compose `attricat`; dla innej nazwy ustaw `ATTRICAT_COMPOSE_PROJECT`. Etykietami Loki zostają tylko `level`, `service`, `container` i `job`; `request_id`, `route` i `trace_id` są metadanymi strukturalnymi. W Grafanie dodaj w źródle danych Loki pole pochodne `trace_id` z odnośnikiem do Tempo.
4. W Grafanie otwórz **Dashboards → New → Import**, prześlij `grafana-dashboard.json` i wybierz swoje źródła danych Prometheus i Loki.

Dostosuj progi alertów do wolumenu importów i eksportów.

### Centralny serwer monitorowania

Jedna Grafana z Prometheusem, Loki i Tempo może obserwować wiele wdrożeń. Serwer przyjmuje Prometheus remote write, wysyłki do Loki i OTLP przez HTTP z uwierzytelnianiem basic oraz raporty Grafana Faro. Na każdym hoście wdrożenia:

1. Umieść hasło przyjmowania danych serwera w katalogu sekretów jako `central_ingest_password`, obok `api_metrics_token` i `file_worker_metrics_token`.
2. Ustaw `ATTRICAT_LOG_FORMAT=json`, `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://alloy:4317`, `ATTRICAT_FARO_URL` na `/faro/collect` serwera i `ATTRICAT_FARO_ENVIRONMENT` na nazwę wdrożenia.
3. Uruchom `compose.exporters.yml`, a następnie `CENTRAL_URL=… DEPLOYMENT=… HOST_NAME=… docker compose -f deploy/monitoring/compose.alloy-central.yml up -d`.

Każda seria, wiersz logu i span dostaje etykiety `deployment` i `host`; każdej maszynie wdrożenia na wielu hostach nadaj własną `HOST_NAME`. Używają ich filtry pulpitu **Deployment** i **Host**, a reguły alertów grupują według nich, więc dwa wdrożenia nigdy nie łączą się w jeden alert. Raporty przeglądarki biorą `deployment` ze środowiska Faro.

Aby wiedzieć, że wdrożenie nie działa, nawet gdy padł cały jego host, sprawdzaj je z serwera monitorowania: uruchom `blackbox_exporter` z `blackbox.yml` i wypisz `https://…/health/ready` każdego wdrożenia w zadaniu `attricat-probe`. `AttricatEndpointDown` wywołuje `page` po dwóch minutach nieudanych sprawdzeń, `AttricatDeploymentSilent`, gdy wdrożenie, które raportowało w ostatniej dobie, przestaje, a `AttricatCertificateExpiring` ostrzega dwa tygodnie przed wygaśnięciem certyfikatu. Kieruj alerty do ludzi przez Alertmanager lub punkt kontaktowy Grafana Alerting.

## Telemetria przeglądarki

Ustaw `ATTRICAT_FARO_URL` na kolektor [Grafana Faro](https://grafana.com/oss/faro/), na przykład aplikację Frontend Observability w Grafana Cloud lub `faro.receiver` w Alloy, a aplikacja webowa będzie zgłaszać to, co widzą przeglądarki użytkowników:

- nieobsłużone błędy wraz ze śladami stosu;
- wskaźniki Web Vitals i czasy ładowania stron;
- czasy pobierania plików i żądań API, które wczytuje strona;
- stronę, na której ktoś jest, nazwaną według trasy, na przykład `/records/$recordId/`, nigdy według rekordu.

Każde zgłoszenie zawiera wersję wydania oraz środowisko z `ATTRICAT_FARO_ENVIRONMENT`. Zanim cokolwiek opuści przeglądarkę, z każdego adresu URL usuwane są parametry zapytania i fragmenty, bo tam trafiają wyszukiwane teksty i filtry. Wyjście konsoli nie jest wysyłane i nie jest dołączana tożsamość użytkownika. Komunikaty błędów są wysyłane bez zmian, więc traktuj kolektor jako część przetwarzania danych.

Kolektor musi przyjmować żądania z adresu aplikacji: w Grafana Cloud dodaj go do dozwolonych źródeł aplikacji, a przy `compose.alloy.yml` ustaw `FARO_ALLOWED_ORIGIN`. Odbiornik nasłuchuje na `127.0.0.1:12347`; udostępnij go przez reverse proxy i ustaw `ATTRICAT_FARO_URL` na ten adres zakończony `/collect`. W Loki raporty przeglądarki mają `service="web"` i etykietę `kind`: `exception`, `event`, `measurement` lub `log`. Gdy zmienna nie jest ustawiona, przeglądarki nie wczytują niczego dodatkowo i niczego nie wysyłają.


## Zużycie pamięci

Jako punkt odniesienia: tyle pamięci zużyły jeden proces API, jeden proces roboczy plików i PostgreSQL na jednej maszynie amd64 z 5000 rekordów i jednym rozszerzeniem. Są to najwyższe wartości pokazane przez `docker stats` w każdej czynności, bez pamięci podręcznej plików. Traktuj je jako punkt wyjścia i porównuj z własnym katalogiem i ruchem.

| Czynność | API | Proces roboczy plików | PostgreSQL |
| --- | --- | --- | --- |
| Bezczynność po uruchomieniu | 45 MiB | 3 MiB | 100 MiB |
| Wyszukiwanie i odczyty od 16 klientów | 300 MiB | 3 MiB | 310 MiB |
| Zapisy uruchamiające rozszerzenie, od 8 klientów | 310 MiB | 4 MiB | 510 MiB |
| Przetwarzanie 24 obrazów o rozdzielczości 6 megapikseli, po 3 naraz | 400 MiB | 300 MiB | 510 MiB |
| 16 logowań naraz, cztery razy | 810 MiB | 100 MiB | 550 MiB |

Największy skok powoduje haszowanie haseł, a API zachowało tę pamięć przez co najmniej 90 sekund pomiaru po nim, więc wysoka wartość po serii logowań sama w sobie nie oznacza wycieku. Zachowaj limit 2 GiB z [listy kontrolnej dla produkcji](/pl/operate/deployment/#lista-kontrolna-dla-produkcji). Większe obrazy wymagają więcej pamięci procesu roboczego plików, do wartości `FILE_WORKER_MAX_PIXELS`, której ten pomiar nie osiągnął.

## Czas obsługi żądań

Każda odpowiedź API ma nagłówek `Server-Timing` z łącznym czasem obsługi (`app;dur=…`). Narzędzia deweloperskie przeglądarki pokazują go w szczegółach czasu żądania. Odpowiedzi stanu danych informują też, czy użyto bufora.

## Logi i ślady

API i proces roboczy plików zapisują ustrukturyzowane zdarzenia sterowane przez `RUST_LOG`. `ATTRICAT_LOG_FORMAT=json` zapisuje jeden obiekt JSON w wierszu, z polami żądania, do którego należy wiersz, takimi jak `request_id`, `route` i `status`, a gdy ślady są eksportowane, także z jego `trace_id` i `span_id`. Domyślny format `text` jest przeznaczony dla ludzi i jest kolorowany tylko w terminalu. Każde żądanie ma `x-request-id`, zwracany w odpowiedzi i zapisywany w dzienniku audytu, dzięki czemu możesz znaleźć wiersze logu dla zmiany zgłoszonej przez użytkownika.

Ustaw `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, aby wysyłać ślady do kolektora OTLP/gRPC.

Logi i ślady nigdy nie zawierają kluczy obiektów, nazw plików, haseł ani tokenów.

## Nieudane dostarczenia zdarzeń

Zmiany w katalogu tworzą wewnętrzne zdarzenia, które konsumują przepływy pracy, reguły i rozszerzenia. Dostarczenie, które stale się nie udaje, domyślnie po pięciu próbach staje się **martwą wiadomością (dead letter)**.

1. Wyświetl martwe wiadomości (wymaga `data_health.read`):

   ```sh
   acli event dead-letters
   ```

   Każdy wpis zawiera identyfikatory konsumenta i zdarzenia, nazwę konsumenta, typ zdarzenia, liczbę prób, czas niepowodzenia i ostatni błąd.

2. Usuń przyczynę: w rozszerzeniu, w zewnętrznej zależności lub w danych.
3. Upewnij się, że ponowne wykonanie procedury obsługi jest bezpieczne.
4. Ponów dostarczenie (wymaga `roles.manage`):

   ```sh
   acli event replay <consumer-id> <event-id>
   ```

Ponowienie dostarczenia reguły lub przepływu pracy nie zeruje licznika prób, więc jeśli znów się nie powiedzie, od razu wraca do martwych wiadomości. Dostarczenie do rozszerzenia zaczyna od nowa z pięcioma próbami. Nie ponawiaj wielokrotnie tego samego dostarczenia bez usunięcia przyczyny.

Wykonania reguł i przepływów pracy oraz operacje rozszerzeń mają własne martwe wiadomości i polecenia ponawiania; zobacz [Reguły](/pl/builders/rules/), [Przepływy pracy](/pl/builders/workflows/) i [Operacje](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/operations.md).

## Ponawianie przetwarzania plików

Plik, którego przetwarzanie trwale się nie powiodło, można ponownie dodać do kolejki:

```sh
docker run --rm --env-file attricat.env ghcr.io/attricat/attricat@sha256:… file-worker --retry <job-uuid>
```
