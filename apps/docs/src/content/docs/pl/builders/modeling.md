---
title: Modelowanie katalogu
description: Zdecyduj, co ma być schematem, atrybutem, relacją, a co kontekstem. Poznaj wzorce dla taksonomii, tagów, hierarchii i tłumaczeń.
---

Większość pytań o modelowanie w Attricat sprowadza się do czterech elementów. Wybierz właściwy od początku; późniejsza zmiana oznacza migrację danych.

| Użyj | Do | Przykład |
| --- | --- | --- |
| **Schematu rekordu** | Czegoś z własną tożsamością, nazwą lub cyklem życia | Produkt, kategoria, marka, dostawca |
| **Atrybutu skalarnego** | Faktu dotyczącego jednego rekordu | SKU, tytuł, waga, data premiery |
| **Relacji** | Powiązania między rekordami | Produkt → kategorie, produkt → marka |
| **Kontekstu** | Zakresu, w którym wartości się różnią | Rynek, język, kanał sprzedaży, sklep |

`kind: record`.

## Klasyfikacje to rekordy

Tagi, etykiety, kategorie, kolory, materiały i certyfikaty powinny być rekordami powiązanymi relacjami. Nie modeluj ich jako łańcuchów znaków ani list łańcuchów znaków.

Klasyfikacja zwykle potrzebuje tego, czego łańcuch znaków nie zapewni: stałej tożsamości po zmianie nazwy, przetłumaczonej nazwy, rodzica w hierarchii, opisu, właściciela. Rekord ma to wszystko, a relacja zapisuje, które klasyfikacje mają zastosowanie.

```yaml
format_version: 1
code: material
name: Material
kind: record

attributes:
  - code: name
    value_type: string

  - code: code
    value_type: string
    context_editable: default

views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
```

```yaml
attributes:
  # On product
  - code: materials
    value_type: relationship
    target_blueprint: material
```

Kilka wskazówek:

- **Jeden schemat na słownik.** Kolor nie jest kategorią tylko dlatego, że oba pojawiają się przy produkcie. Trzymaj je osobno, chyba że mają wspólne znaczenie i cykl życia.
- **Nazywaj relacje zgodnie z ich znaczeniem.** `materials` i `certifications` są czytelniejsze niż ogólne `tags`. Zachowaj ogólną relację `labels` dla adnotacji, które przecinają wiele dziedzin.
- **Zachowaj stały atrybut z kodem**, gdy potrzebują go integracje, i zadeklaruj go jako [klucz unikalny](/pl/builders/validation/#klucze-unikalne), aby nie dało się go użyć ponownie. Same relacje zawsze używają UUID rekordu.
- **Użyj atrybutu skalarnego** dla wartości wewnętrznych i niewspółdzielonych: SKU, notatki tekstowej.

### Pojedynczy wybór i powiązania wyłączne

`cardinality: one` sprawia, że relacja pozwala wybrać tylko jeden cel. Wiele produktów nadal może mieć tę samą markę:

```yaml
attributes:
  - code: brand
    value_type: relationship
    target_blueprint: brand
    cardinality: one
```

Dodaj `target_cardinality: one` tylko wtedy, gdy każdy cel może zostać przypisany tylko raz, na przykład produkt i jego unikalny rekord kodu kreskowego.

### Powiązania z kilkoma rodzajami rekordów

Relacja może wskazywać dowolny schemat, jeden schemat albo listę schematów. Użyj listy, gdy powiązanie ma jasne znaczenie, ale więcej niż jeden rodzaj celu, np. przedmiot oceny zgodności:

```yaml
attributes:
  - code: subject
    value_type: relationship
    target_blueprints: [product, product_revision, material, part]
```

Powiązania z innymi schematami są odrzucane, pole relacji przeszukuje wymienione schematy, a każdy z nich może pokazać powiązania blokiem `incoming_relationship_list`. Zamiast jednej nieograniczonej relacji wybieraj jedną relację na znaczenie.

Kolumny tabeli, filtry, sortowanie i [składnia wyszukiwania](/pl/guides/search-syntax/) mogą przejść przez tę relację do atrybutów jej schematów docelowych, na przykład `subject.name`. Atrybuty wspólne dla kilku schematów, zadeklarowane raz w mixinie, działają w takiej ścieżce jak jeden atrybut. Atrybut, który ma tylko część schematów, ma wartość tylko w rekordach powiązanych z tymi schematami. Zobacz [Tabela Przeglądarki rekordów](/pl/builders/views/#tabela-przeglądarki-rekordów).

### Rekordy, które są częścią innego

Niektóre rekordy istnieją tylko w ramach innego, np. pozycje zamówienia albo materiały zlecenia produkcyjnego. Daj schematowi pozycji wymaganą relację `cardinality: one` do zamówienia i zadeklaruj w zamówieniu atrybut [`owned_records`](/pl/reference/blueprint/#rekordy-składowe), który go wskazuje. Pozycje są wtedy pokazywane jako edytowalna tabela na stronie zamówienia, kopiowane przy duplikowaniu zamówienia, usuwane razem z nim, podlegają blokadom jego statusu i przydziałom dostępu, a zamówienie można wyszukać przez to, na co wskazują. Zwykła relacja zwrotna do zamówienia nie daje żadnej z tych rzeczy; używaj jej dla powiązań między rekordami, które istnieją samodzielnie.

### Klucze biznesowe

Numery części, dokumentów czy inwentarzowe identyfikują rekord dla ludzi i innych systemów. Zadeklaruj je jako [klucze unikalne](/pl/builders/validation/#klucze-unikalne); łącz atrybuty, gdy identyfikator jest unikalny tylko w obrębie czegoś innego, np. oznaczenie wersji w obrębie dokumentu albo numer części w obrębie producenta.

## Hierarchie

Dodaj do schematu klasyfikacji relację do niego samego:

```yaml
attributes:
  # On category
  - code: parent
    value_type: relationship
    target_blueprint: category
    tree: true
    context_editable: default
```

`tree: true` sprawia, że relacja jest jednokrotnego wyboru, i odrzuca każde powiązanie, które uczyniłoby kategorię własnym przodkiem (`409 relationship_cycle`). Dla struktur, w których rekord może mieć kilka celów, ale nigdy nie może wrócić do siebie, takich jak zależności czy łańcuchy poprzedników, użyj `acyclic: true`. Oba ustawienia wymagają `context_editable: default`, więc hierarchia jest taka sama w każdym kontekście. Publikacja któregokolwiek z nich na istniejących danych zgłasza cykle, które już istnieją.

**Przeglądarka rekordów** wykrywa relacje odwołujące się do własnego schematu i zamienia filtr dla `product.categories` w drzewo z sumowanymi licznikami. Wybranie *Shirts* obejmuje także produkty przypisane do kategorii podrzędnych. Zobacz [Przeglądanie rekordów](/pl/guides/explore/#fasety-relacji).

Aby pokazać ścieżkę na stronie produktu, użyj komponentu [`attricat.relationship_hierarchy`](/pl/builders/views/#hierarchie). Aby wykryć kategorię, która stała się własnym przodkiem, dodaj regułę z predykatem [`acyclic`](/pl/builders/rules/#predykaty).

## Ograniczenia obejmujące relacje

Niektóre ograniczenia dotyczą dwóch rekordów: zakłady na certyfikacie muszą należeć do dostawcy z certyfikatu, a niezgodności nie można zamknąć, dopóki wskazujące ją działanie korygujące jest otwarte. Zapisz je w rekordzie, do którego ograniczenie należy, jako [kontrolę `linked` lub `referenced_by`](/pl/builders/validation/#sprawdzaj-powiązane-rekordy).

- **Jeden krok.** Kontrola odczytuje rekordy, które wskazuje zapisywany rekord, albo rekordy, które go wskazują, i na tym się zatrzymuje. Jeśli ograniczenie wymaga dwóch kroków, dodaj relację lub atrybut, który przybliży potrzebną wartość o jeden krok.
- **Ograniczony zakres.** Kontrola odczytuje najwyżej 200 powiązanych rekordów na relację i 1000 rekordów wskazujących. Relacje, które mają być sprawdzane, utrzymuj małe; kontrole na większych zbiorach nie przechodzą.
- **Sprawdzane przy zapisie właściciela.** Zmiana powiązanego rekordu nie jest odrzucana. Połącz kontrolę z [regułą](/pl/builders/rules/#zmiany-w-powiązanych-rekordach) wyzwalaną zdarzeniem, aby rekordy, których to dotyczy, były zgłaszane jako ustalenia.
- **Dla każdego kontekstu.** Powiązane rekordy są odczytywane w tym samym kontekście co zapisywany rekord, więc relacja, która różni się między rynkami, jest sprawdzana osobno dla każdego rynku.

## Konteksty

Drzewo kontekstów opisuje, gdzie wartości się różnią. Zaplanuj je przed dodaniem wielu nadpisań, ponieważ dziedziczenie podąża za drzewem.

```text
default
├── PL            (language: pl)
│   ├── PL-web
│   └── PL-marketplace
└── DE            (language: de)
    └── DE-web
```

W tym drzewie opis produktu zapisany w `PL` jest używany przez `PL-web` i `PL-marketplace`, chyba że ustawią własny.

- **Konteksty nie są automatycznie językami.** Jeśli drzewo odpowiada lokalizacjom, zapisz to w `data` kontekstu (na przykład `{"language": "pl"}`) i w konwencjach zespołu.
- **Łącz wymiary ostrożnie.** Jedno drzewo może łączyć rynek i kanał, jak powyżej, ale każda potrzebna kombinacja musi istnieć jako węzeł.
- **Decyduj dla każdego atrybutu.** `context_fallback: none` zatrzymuje dziedziczenie wartości, które nigdy nie mogą trafić do kontekstu potomnego, takich jak promocja w jednym kanale. `context_editable: default` blokuje wartości globalne, takie jak SKU.
- **Tłumacz nazwy klasyfikacji na miejscu.** `name` materiału może mieć nadpisania w kontekstach językowych. Selektory relacji i kolumny tabeli pokazują etykietę rozstrzygniętą w wybranym kontekście.
- **Relacje też zależą od kontekstu.** Produkt może mieć inny zestaw kategorii na jednym z rynków.

Konteksty pełnią też rolę [kanałów eksportu](/pl/guides/publishing/), gdy włączysz dla nich eksport.

## Wielokrotne użycie atrybutów

Definicje atrybutów można współdzielić na dwa sposoby.

**Mixiny** współdzielą atrybuty między schematami. Mixin to schemat z `kind: mixin`; inne schematy przypinają przez include jedną konkretną wersję i wybierają jej atrybuty przez `from`. Używaj ich dla grup pól, których wiele schematów potrzebuje w tej samej postaci, np. SEO lub wymiarów. Zobacz [Tworzenie schematu](/pl/builders/blueprints/#krok-9-udostępnij-atrybuty-w-mixinie).

**Atrybuty wielokrotnego użytku** to rejestr pojedynczych definicji atrybutów w obszarze roboczym, zarządzany w **Zarządzanie → Atrybuty wielokrotnego użytku**. Edytorzy mogą dołączyć opublikowany atrybut wielokrotnego użytku lub ich grupę do pojedynczego rekordu. Używaj ich dla okazjonalnych pól, których potrzebują tylko niektóre rekordy i które nie należą do schematu. Definicja jest zapisana w YAML:

```yaml
code: country_of_origin
name: Country of origin
value_type: string
searchable: true
```

`code`, `name` i `value_type` są wymagane. Pozostałe klucze to `value_schema`, `default_value`, `tags`, `context_fallback`, `context_editable`, `readonly`, klucze relacji `target_blueprint_code`, `cardinality` i `target_cardinality` oraz `file_policy` dla plików: mapowanie [kluczy plików](/pl/reference/blueprint/#klucze-plików) schematu, sprawdzane przy zapisie, z tymi samymi wartościami domyślnymi. Inaczej niż w schemacie `value_schema` jest mapowaniem YAML, a nie JSON-em w łańcuchu znaków, a typ `json` nie jest dozwolony. Są też `searchable`, który uwzględnia wartości w wyszukiwaniu i filtrach **Przeglądarki rekordów**, oraz `facetable`, który razem z `searchable` udostępnia atrybut w **Dodaj filtr** w **Przeglądarce rekordów**. Każda zmiana tworzy nową wersję; wersję trzeba opublikować, zanim będzie można ją dołączyć. Przestrzeń nazw pochodzi z obszaru roboczego, więc pełny kod atrybutu wielokrotnego użytku to `<namespace>:<code>`. Edytor otwiera się w trybie **Wizualny**: to formularz z tymi samymi ustawieniami co atrybut w [wizualnym edytorze schematów](/pl/builders/blueprints/#edytor-wizualny) oraz opcjami **Uwzględnij w wyszukiwaniu** i **Filtr w przeglądarce rekordów**. Powiązanie wskazuje rekordy jednego schematu. Pliki oferują Plik, Zdjęcie i Galerię oraz ustawienia **kilka plików** i **tylko obrazy**; pozostałe ustawienia przesyłania, statusy i inne klucze zostają w YAML. Przełącz na **YAML**, aby skorzystać z przykładów, gotowych fragmentów i wszystkich kluczy; oba tryby mają kontrole zapisu podczas pisania i podgląd pola. Zobacz [Edytor w aplikacji internetowej](/pl/builders/blueprints/#edytor-w-aplikacji-internetowej).

**Grupa** to nazwany zestaw atrybutów wielokrotnego użytku, wskazanych przez pełne kody. Zastosowanie grupy dołącza najnowszą opublikowaną w tym momencie rewizję każdego atrybutu, a jeśli rekord ma już któryś z nich, cała grupa zostaje odrzucona. Opublikowanie rewizji obejmuje więc każde kolejne zastosowanie bez edycji grupy. Edycja lub usunięcie grupy zmienia tylko kolejne zastosowania: rekordy zachowują atrybuty i rewizje, które już mają. Kodu grupy nie można zmienić.

Tworzenie i publikowanie atrybutów wielokrotnego użytku oraz zarządzanie grupami wymaga uprawnienia `blueprints.write`. Dołączenie takiego atrybutu do rekordu wymaga uprawnienia `records.write` do tego rekordu.

## Przypisz odpowiedzialność

Zapisuj osobę odpowiedzialną za rekord, na przykład wykonawcę, właściciela czy recenzenta, w **atrybucie użytkownika lub zespołu**, a nie jako dowolny tekst. Dowolny tekst nie sprawdza, czy osoba istnieje i nadal należy do obszaru roboczego, i nie nadaje się do pewnego filtrowania. Atrybut użytkownika lub zespołu to atrybut `string` z adnotacją `x-attricat-principal`, która określa, co przyjmuje:

```yaml
attributes:
  - code: reviewer
    name: Recenzent
    value_type: string
    value_schema: |-
      {
        "type": "string",
        "x-attricat-principal": { "version": 1, "kinds": ["user", "team"] }
      }
```

- Pole oferuje listę aktywnych członków obszaru roboczego i zespołów, a rekord wyświetla wybraną nazwę. Użyj `"kinds": ["user"]`, gdy odpowiedzialność musi należeć do jednej osoby.
- Zapis sprawdza, czy nowa wartość to aktywny członek lub istniejący zespół. Rekord przypisany do osoby, która odeszła, zachowuje przypisanie i pokazuje je jako nieaktywne, dopóki ktoś go nie zmieni.
- W Przeglądarce filtruj atrybut według osoby lub zespołu albo wybierz **Przypisane do mnie (lub moich zespołów)**. Zapisane wyszukiwania z takim filtrem działają dla każdego, kto je otworzy.
- [Zespołami](/pl/operate/workspaces/#zespoły) zarządza się w **Zarządzanie → Zarządzanie obszarem roboczym → Zespoły**. Przypisanie zapisuje zespół, więc zmiana jego składu nigdy nie zmienia rekordów.
- Przypisanie nie nadaje ani nie ogranicza dostępu. [Wymagania przejść](/pl/builders/validation/#kto-może-wykonać-przejście) statusu sprawdzają osobę zapisującą zmianę, a nie osobę przypisaną, a predykaty reguł mogą jedynie sprawdzić, czy rekord jest przypisany, lub porównać wartość ze stałym użytkownikiem lub zespołem. Nie da się zadeklarować zasady „zamknąć może tylko osoba przypisana”; użyj zamiast tego ról lub [rozdzielenia obowiązków](/pl/builders/validation/#kto-może-wykonać-przejście).

Dokładne zasady opisuje sekcja [Przypisania użytkowników i zespołów](/pl/reference/blueprint/#przypisania-użytkowników-i-zespołów).

## Tagi systemowe i metadane

Każdy rekord ma też `system_tags` (zbiór łańcuchów znaków) i `system_metadata` (obiekt JSON do 64 KiB). Znajdują się poza schematem, nie są wersjonowane i nie są pokazywane w widokach. Służą automatyzacji: oznaczaniu partii do przetworzenia, zapisywaniu źródła importu lub oznaczaniu rekordu do przeglądu. Przepływy pracy mogą je zmieniać, a reguły mogą sprawdzać tagi. Wyszukiwanie może filtrować po tagach systemowych. Użytkownicy widzą je na stronie rekordu (bez możliwości edycji) i mogą filtrować po nich Przeglądarkę; zobacz [Znaczniki i metadane](/pl/guides/records/#znaczniki-i-metadane).

Tagi zaczynające się od `attricat.` należą do Attricat, który sam je dodaje i usuwa. Przepływy pracy, rozszerzenia i zapisy przez API nie mogą ich dodawać ani usuwać, ale można według nich filtrować i sortować. Attricat ustawia `attricat.sample` na danych przykładowych z pakietu rozwiązań oraz `attricat.needs_attention` na rekordach z co najmniej jednym otwartym [ustaleniem reguły](/pl/builders/rules/#pracuj-z-ustaleniami). Tagi rozszerzeń mają postać `<id-rozszerzenia>:<tag>`; zobacz [dokumentację API](/pl/reference/api/#tagi-systemowe).

### Tag czy atrybut

Tag systemowy i atrybut mogą oznaczać rekord, na przykład jako wymagający przeglądu, wycofany lub gotowy do synchronizacji. Wybieraj według tego, kto ustawia oznaczenie i kto je odczytuje.

| | Tag systemowy | Atrybut |
| --- | --- | --- |
| Ustawiają | Przepływy pracy, agenci, rozszerzenia i klienci API | Użytkownicy w formularzu rekordu oraz automatyzacja |
| Widoczny | Na stronie rekordu (bez możliwości edycji) oraz jako filtr i kolumna Przeglądarki | W widokach i formularzach |
| Definicja | Brak; dowolny tag można dodać do dowolnego rekordu | W schemacie, z nazwą, typem i regułami wartości |
| Sprawdzają | Reguły (`has_tag`, `missing_tag`) | Schemat wartości, wymagane atrybuty, wymagania przejść statusów i reguły |
| Zależy od kontekstu | Nie | Tak, jeśli atrybut na to pozwala |
| Wersje rekordu | Niewersjonowany | Wersjonowany razem z rekordem |

Używaj tagu systemowego, gdy automatyzacja zarówno ustawia oznaczenie, jak i na nie reaguje, gdy oznaczenie to tymczasowy stan pracy usuwany po jej wykonaniu (`needs-review`, `sync-pending`), albo gdy zapisuje, skąd rekord pochodzi (`import-2026-10`). Tag nie wymaga zmiany schematu, więc działa we wszystkich schematach.

Używaj atrybutu, gdy wartość ustala człowiek lub musi móc ją zmienić, gdy ma się pojawiać w widoku lub formularzu, gdy wymaga walidacji albo gdy liczy się jej historia. Fakt typu tak/nie to atrybut logiczny, a etap cyklu życia to status. Jeśli oznaczenie pochodzi z zarządzanej listy etykiet, takich jak certyfikaty czy kolekcje, zrób z etykiet rekordy i połącz je relacją; zobacz [Klasyfikacje to rekordy](#klasyfikacje-to-rekordy).

Jeśli osoba, która widzi oznaczenie, musiałaby je poprawić, powinno ono być atrybutem.
