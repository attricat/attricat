---
title: Wersje i migracja
description: Jak działają wersje schematów, dlaczego rekordy są przypięte do jednej z nich i jak przenieść je do nowszej wersji.
---

## Szkice, opublikowane wersje i przypinanie

Każdy schemat ma ciąg wersji: 1, 2, 3 i tak dalej.

- Wersja w stanie **szkicu** jest zapisana, ale nieużywana. Żaden rekord nie może z niej korzystać. Ponowny zapis zmian tworzy nową wersję szkicu. Zapisanego szkicu nie można zmienić ani usunąć; nieopublikowany pozostaje nieopublikowany.
- Wersja **opublikowana** jest zamrożona. Jej YAML, atrybuty, widoki i schematy walidacji nigdy się już nie zmieniają.
- Wersja **bieżąca** to najwyższa opublikowana wersja. Korzystają z niej nowe rekordy.

Każdy rekord jest przypięty do wersji, z którą został utworzony lub do której został ostatnio zmigrowany. Jej wartości są walidowane według reguł tej wersji i wyświetlane w jej układzie. Opublikowanie wersji 3 niczego nie zmienia dla rekordu w wersji 2, dopóki ktoś go nie zmigruje.

Dzięki temu wartość zachowuje znaczenie, jakie miała w chwili zapisu, nawet gdy definicja się zmieni.

## Utwórz nową wersję

W aplikacji internetowej otwórz schemat w **Zarządzanie → Schematy** i utwórz nową wersję na podstawie bieżącej. Za pomocą CLI:

```sh
acli blueprint create-version <blueprint-id> --file product-v2.yaml
acli blueprint publish <blueprint-id> 2
```

`code` musi pozostać taki sam, podobnie jak `reset` atrybutu generowanego. Wszystko inne może się zmienić.

## Nieaktualne rekordy

Po opublikowaniu nowszej wersji rekordy w starszych wersjach stają się **nieaktualne**. Znajdziesz je w kilku miejscach:

- **Przeglądarka rekordów** domyślnie pokazuje bieżącą wersję i wyświetla komunikat z linkiem do ukrytych starszych rekordów.
- Wybranie **Wszystkie wersje** w **Przeglądarce rekordów** i posortowanie według kolumny **Schemat** umieszcza najstarsze wersje na początku.
- Strona rekordu oznacza nieaktualny rekord i prowadzi do jej strony aktualizacji.
- **Zarządzanie → Stan danych** zlicza nieaktualne rekordy dla każdego schematu.

## Zmigruj jeden rekord

Otwórz rekord i wybierz jego aktualizację. Attricat porównuje jego bieżące wartości z wersją docelową i zwraca jeden z tych wyników:

| Wynik | Znaczenie | Co zrobić |
| --- | --- | --- |
| `ready` | Każda wartość pasuje do nowej wersji. | Zmigruj. |
| `needs_input` | Wartości rekordu nie pasują do nowej wersji: nowy wymagany atrybut nie ma wartości albo relacje przekraczają nową liczność. | Uzupełnij lub popraw wartości na stronie aktualizacji, a następnie zmigruj. |

Celem jest zawsze bieżąca opublikowana wersja. Migracja w jednym kroku kopiuje wartości do nowej wersji, waliduje je, odbudowuje dane wyszukiwania rekordu i zapisuje migrację. Jeśli cokolwiek się nie powiedzie, nic się nie zmienia.

Za pomocą CLI:

```sh
acli record migrate <record-id>
```

## Zmigruj wiele rekordów

### Z aplikacji internetowej

Gdy istniejące rekordy mogą przejść na nową wersję bez wprowadzania danych, strona schematu udostępnia akcję **Migruj zgodne rekordy**. Dzieje się tak, gdy wersja zmienia to, co rekordy przyjmują, tylko w sposób, w który mieści się każda zapisana wartość: dodaje opcjonalne atrybuty, usuwa atrybuty, znosi wymagania, podnosi limity, dodaje dozwolone wartości, typy plików lub schematy docelowe relacji albo pozwala na więcej powiązań lub plików. Zmiany, które dotyczą tylko etykiet, widoków, wartości domyślnych nowych rekordów, wyświetlania tylko do odczytu lub blokowania (`readonly`, `lock_when_referenced`), nigdy tego nie blokują. Gdy wersja zawęża to, co rekordy przyjmują, na przykład dodaje wymaganie, obniża limit, zmienia typ wartości lub dodaje hierarchię, strona wymienia każdy powód. Uruchamia ona w tle partię, która sprawdza każdy rekord przypięty do dowolnej starszej wersji schematu. Wykonanie partii archiwizuje wartości usuniętych atrybutów; pozostają one w historii wartości. Każdy rekord, którego migracja ma wynik `ready`, zostaje zmigrowany. Pozostałe czekają na przegląd.

Gdy opublikujesz taką wersję na stronie schematu, a część rekordów używa starszych wersji, Attricat od razu zapyta, czy je zmigrować. Wybierz **Rozpocznij migrację**, aby uruchomić tę samą partię, lub **Nie teraz**, aby pozostawić rekordy bez zmian; akcja **Migruj zgodne rekordy** pozostanie dostępna.

Karta **Migracje** schematu pokazuje każdą partię z wersją docelową, postępem i liczbą rekordów zmigrowanych, wymagających przeglądu i zakończonych błędem. Gdy partia dla bieżącej wersji czeka w kolejce lub jest przetwarzana, akcja jest niedostępna.

| Stan partii | Znaczenie |
| --- | --- |
| `queued` | Czeka na proces roboczy. |
| `running` | Jest przetwarzana. |
| `completed` | Sprawdzono każdy kwalifikujący się rekord. Niektóre mogą nadal wymagać przeglądu. |
| `failed` | Zatrzymana po powtarzających się błędach. Rekordy, które już zmigrowała, pozostają zmigrowane. |
| `superseded` | Zastąpiona przez nowszą partię. |

Partie konfigurują dwa ustawienia serwera: `BLUEPRINT_MIGRATION_PAGE_SIZE` i `BLUEPRINT_MIGRATION_CONCURRENCY`. Zobacz [dokumentację konfiguracji](/pl/reference/configuration/#zachowanie-i-limity-katalogu).

### Z CLI

`record migrate-bulk` migruje każdy rekord z wynikiem `ready` z jednej wersji źródłowej i raportuje pozostałe:

```sh
acli record migrate-bulk --blueprint product --from-version 1 --dry-run
acli record migrate-bulk --blueprint product --from-version 1
```

Podsumowanie grupuje rekordy w `ready`, `needs_input` i `failed`. Rekordy wymagające danych są pomijane; rozwiąż je na ich stronach aktualizacji, a następnie uruchom polecenie ponownie.

## Archiwizuj schemat

Zarchiwizuj schemat rekordów, którego nie chcesz już używać. Na stronie schematu wybierz **Archiwizuj**; wymaga to uprawnienia `blueprints.publish`. Zarchiwizowany schemat:

- nie jest oferowany przy tworzeniu rekordów, na liście schematów w Eksploratorze, jako skrót nawigacji, jako cel relacji lub łącza ani przy tworzeniu reguły;
- odrzuca nowe rekordy błędem `blueprint_archived`, także te tworzone przez agentów, rozszerzenia i przykładowe dane pakietów rozwiązań;
- zachowuje istniejące rekordy dostępne do odczytu i edycji, wraz z ich historią, publikacjami i migracjami.

Nie można zarchiwizować schematu, dopóki najnowsza opublikowana wersja innego schematu łączy się z nim lub jest właścicielem jego rekordów; błąd wymienia te schematy. Najpierw zarchiwizuj je albo opublikuj wersje, które już się do niego nie odwołują. Nowa wersja również nie może odwoływać się do zarchiwizowanego schematu.

**Pokaż zarchiwizowane** na stronie Schematy wyświetla zarchiwizowane schematy. Otwórz jeden i wybierz **Przywróć**, aby znów był oferowany. Z CLI użyj `acli blueprint archive <blueprint-id>` i `acli blueprint restore <blueprint-id>`. Przywróć schemat przed zastosowaniem pakietu rozwiązań, którego przykładowe dane tworzą jego rekordy.

## Projektowanie wersji, które migrują bez problemów

- **Dodawaj, nie zmieniaj.** Nowy opcjonalny atrybut pozostawia każdy rekord w stanie `ready`.
- **Nie używaj ponownie kodów.** Jeśli `weight` zmienia jednostkę z gramów na kilogramy, dodaj `weight_kg` i wycofaj `weight`. Ponowne użycie kodu sprawia, że stare wartości wyglądają na poprawne, choć są błędne.
- **Najpierw poluzuj, potem zaostrz.** Opublikuj wersję, która dodaje pole, uzupełnij je w całym katalogu, a potem opublikuj wersję, która czyni je wymaganym.
- **Uważaj na liczność.** Zmiana relacji z `many` na `one` blokuje każdy rekord, który ma więcej niż jeden cel.
- **Aktualizuj include świadomie.** Nowa wersja mixinu trafia do schematu dopiero wtedy, gdy opublikujesz wersję schematu, która na nią wskazuje.
