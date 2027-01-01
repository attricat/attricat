---
title: Publikowanie
description: Zatwierdzaj rekordy do eksportu w poszczególnych kanałach i dowiedz się, kiedy zatwierdzenie zostaje cofnięte.
---

Publikacja zapisuje, że ktoś zatwierdził rekord dla kanału. System zewnętrzny, taki jak eksport przez konektor lub integracja ze sklepem, może wtedy wysyłać tylko zatwierdzone rekordy.

Publikacja zatwierdza rekord w jego obecnym stanie; Attricat nie przechowuje kopii. Jeśli rekord się zmieni, Attricat cofa zatwierdzenie, dopóki ktoś nie opublikuje go ponownie, więc rekord trafia do kanału dopiero wtedy, gdy ktoś przejrzy jego aktualny stan.

## Włącz kanały

Kanałem może być dowolny kontekst. Otwórz **Zarządzanie → Eksporty** i włącz **Kanał eksportu** dla kontekstów, do których publikujesz, na przykład `PL-web` i `DE-web`.

Włączenie kanału wymaga uprawnienia `contexts.write`.

## Opublikuj rekord

Na stronie rekordu ikona globu na pasku narzędzi pokazuje stan publikacji rekordu w wybranym kontekście. Jej podpowiedź mówi **Opublikowano**, **Nieopublikowano** lub **Zmieniono od zatwierdzenia** oraz kto i kiedy opublikował rekord. Jeśli wybrany kontekst nie jest kanałem, podpowiedź mówi **To nie jest kanał eksportu**. Przełącz karty kontekstów w sekcji **Dane**, aby zobaczyć inny kanał.

Publikuj z menu **Akcje** rekordu:

- **Opublikuj** zatwierdza rekord dla wybranego kanału. Gdy rekord jest już w nim opublikowany, pozycja nazywa się **Opublikuj ponownie**.
- **Opublikuj we wszystkich kanałach** zatwierdza go jednocześnie dla każdego włączonego kanału.
- **Cofnij publikację** wycofuje zatwierdzenie dla wybranego kanału. Pojawia się, gdy rekord jest w nim opublikowany lub był, dopóki zmiana nie wycofała zatwierdzenia.

Gdy zmiana rekordu lub jego kontekstu wycofa zatwierdzenie, stan to **Zmieniono od zatwierdzenia**. **Opublikuj** zatwierdza zmiany. **Cofnij publikację** każe eksporterom wycofać wersję, którą mogą nadal pokazywać; zobacz [Eksporty](#eksporty).

W **Przeglądarce rekordów** wybierz kanał jako kontekst, aby zobaczyć kolumnę **Publikacja (*kontekst*)**. Posortuj ją, aby przenieść nieopublikowane rekordy na górę. Menu wiersza oferuje wtedy także **Opublikuj**, a gdy publikację rekordu można cofnąć, także **Cofnij publikację**.

Publikowanie wymaga uprawnienia `records.publish`. Mają je role właściciela i administratora; edytorzy go nie mają.

Za pomocą CLI:

```sh
acli record publication list <record-id>
acli record publication publish <record-id> --context-id <channel-context-id>
acli record publication publish-all <record-id>
acli blueprint publish-records-all <blueprint-id> <version>
```

Ostatnie polecenie publikuje naraz wszystkie rekordy rewizji schematu, najwyżej 20 000. Gdy rewizja ma ich więcej, żądanie zwraca `422 bulk_publish_too_large` i nic nie zostaje opublikowane; opublikuj jej rekordy pojedynczo.

## Wymagaj kontroli przed publikacją

Kanał może odrzucać rekordy, które nie są gotowe, na przykład portal dostawców, do którego nigdy nie może trafić produkt bez SKU lub z wygasłym certyfikatem. W **Zarządzanie → Eksporty** ustaw **Kontrole publikacji** kanału: **Wymagane reguły** i **Wymagaj poprawnego rekordu**. Przez API:

```http
PUT /publication-channels/{context_id}
{"enabled": true, "required_rule_codes": ["has-sku", "certificate-valid"], "require_valid_record": true}
```

- `required_rule_codes` zawiera do 32 kodów [reguł jakości danych](/pl/builders/rules/). Wymieniona reguła dotyczy rekordu, gdy reguła o tym kodzie jest włączona dla schematu rekordu, [pasuje](/pl/builders/rules/#reguły-i-rewizje-schematu) do rewizji schematu rekordu i nie jest powiązana z innym kontekstem. Reguły, które nie mają zastosowania, są pomijane. Działa każdy predykat, także `unique` i `stale`. Każdy kod musi wskazywać regułę istniejącą w obszarze roboczym, dlatego literówka kończy się błędem `422 invalid_input`, zamiast po cichu wyłączyć kontrolę.
- `require_valid_record` ponownie sprawdza schemat rekordu i jego [kontrole](/pl/builders/validation/#porównuj-atrybuty-za-pomocą-kontroli) w kontekście kanału. Wychwytuje to problemy, które pojawiają się bez edycji, np. kontrolę `relative_date` daty wygaśnięcia.
- Oba pola są opcjonalne. Pominięcie pola zachowuje jego bieżące ustawienie. `GET /publication-channels` je pokazuje.

Attricat ocenia kontrole w chwili publikacji, w kontekście kanału. Nie korzysta z zapisanych ustaleń, więc poprawka liczy się od razu.

Jeśli kontrola nie przejdzie, nic nie zostaje opublikowane, a żądanie zwraca `422 publication_checks_failed`. `error.details.context` to kod kanału, a `error.details.violations` wymienia reguły i kontrole, które nie przeszły, w tym samym formacie co [błędy walidacji](/pl/builders/validation/#błędy-i-ich-naprawa). Dotyczy to działań **Opublikuj**, **Opublikuj we wszystkich kanałach** oraz publikowania wszystkich rekordów schematu. Przy publikacji zbiorczej jeden rekord, który nie przejdzie kontroli, powoduje odrzucenie całego żądania, a `evidence.record_id` każdego naruszenia wskazuje ten rekord.

Gdy rekord nie jest gotowy do publikacji w wybranym kanale, obok ikony publikacji pojawia się etykieta **Niegotowe**, a jej podpowiedź podaje powody. Pozycja **Opublikuj** w menu **Akcje** jest wtedy wyłączona. **Opublikuj we wszystkich kanałach** jest wyłączona, dopóki którykolwiek kanał nie jest gotowy, i wymienia te kanały. Aby sprawdzić gotowość przez API bez publikowania, wywołaj `GET /records/{id}/publications/readiness`. Zwraca każdy włączony kanał z polami `ready` i `violations`. Popraw wskazane atrybuty lub powiązane rekordy, o których mówią komunikaty, i opublikuj ponownie.

## Co cofa publikację

Domyślnie każda zmiana rekordu cofa wszystkie jego publikacje w kanałach: zmiany wartości, relacji, plików, metadanych systemowych i aktualizacje schematu. Na stronie rekordu każde pole jest zapisywane jako osobna zmiana, więc publikacje cofa już zapisanie pierwszego pola.

Zmiana lub usunięcie kontekstu cofa publikacje w tym kanale, ponieważ może zmienić wynikowe wartości każdego rekordu w tym kontekście.

Usunięcie rekordu cofa wszystkie jego publikacje.

## Zachowaj publikację po zaufanych edycjach

Schemat może wskazać role, których edycje zachowują istniejące publikacje:

```yaml
publication:
  retain_on_edit_roles: [admin, product_owner]
```

Role muszą istnieć w chwili publikowania wersji schematu. To ustawienie nie pozwala nikomu edytować ani publikować; nadal potrzebne są odpowiednie uprawnienia. Nie dotyczy zmian ani usuwania kontekstu, które zawsze cofają publikację.

Zaufana edycja nadal musi przejść [kontrole publikacji](#wymagaj-kontroli-przed-publikacją) każdego kanału. Po edycji Attricat ponownie uruchamia kontrole wszystkich kanałów, w których rekord jest opublikowany, i cofa publikacje tam, gdzie kontrole już nie przechodzą. Pozostałe publikacje zostają. Na przykład usunięcie SKU zachowuje publikację w kanale bez kontroli, ale cofa ją w kanale, który wymaga reguły `has-sku`.

## Eksporty

Zadania eksportu konektora zadeklarowane w schemacie uruchamiają się raz dla każdego włączonego kanału i obejmują tylko rekordy opublikowane w tym kanale w chwili odczytu każdej strony. Rekord, którego publikację cofnięto w trakcie eksportu, nie trafia do kolejnych stron. Danych już wysłanych do systemu zewnętrznego nie można wycofać. Zobacz [Zadania konektorów](/pl/reference/blueprint/#zadania-konektorów).

Eksportery do marketplace'ów i sklepów internetowych mogą też wycofać rekord z miejsca docelowego po cofnięciu jego publikacji lub usunięciu. Gdy publikację cofnęła zmiana rekordu lub jego kontekstu, eksporter może zamiast tego pozostawić ostatnią zatwierdzoną wersję, dopóki ktoś nie opublikuje rekordu ponownie; zależy to od rozszerzenia. Aby wycofać taką pozycję, wybierz **Cofnij publikację** albo usuń rekord. Stan eksportu każdego rekordu widać na jego [karcie Eksporty](/pl/guides/records/#eksporty).
