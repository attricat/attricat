---
title: Podstawowe pojęcia
description: Idee stojące za modelem danych Attricat, wyjaśnione na jednym przykładzie.
---

Ta strona prowadzi jeden przykład, sprzedawcę odzieży działającego w Polsce i Niemczech, przez wszystkie pojęcia Attricat.

## Obszar roboczy

Obszar roboczy to jeden katalog. Ma własnych członków, role, schematy, rekordy, konteksty, rozszerzenia i dziennik audytu. Obszary robocze nie współdzielą niczego między sobą.

Użytkownicy logują się do obszaru roboczego za pomocą jego **identyfikatora logowania**, na przykład `retailer.example`, oraz swojego adresu e-mail i hasła.

## Schematy

Schemat opisuje jeden rodzaj rekordu. Sprzedawca ma schematy `product`, `category`, `brand` i `material`.

Schemat jest zapisany w YAML i zawiera listę **atrybutów**, z których każdy ma typ:

```yaml
format_version: 1
code: product
name: Product
kind: record

attributes:
  - code: title
    value_type: string

  - code: price
    value_type: number

  - code: categories
    value_type: relationship
    target_blueprint: category

views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
```

Schemat może też definiować schematy walidacji, układy stron i zadania konektorów. Reguły jakości danych tworzy się osobno i sprawdzają one rekordy schematu.

**Mixiny** to schematy, które istnieją tylko po to, by inne schematy pobierały z nich atrybuty przez include. Sprzedawca trzyma pola SEO w mixinie `seo`, używanej zarówno przez `product`, jak i `category`.

## Wersje

Każda zmiana schematu to nowa **wersja**: 1, 2, 3. Wersja zaczyna się jako szkic i po opublikowaniu staje się niezmienna.

Gdy sprzedawca dodaje `care_instructions` w wersji 2, produkty utworzone w wersji 1 zachowują wersję 1. Zostają oznaczone jako nieaktualne, a reguły wersji 2 nie obowiązują ich, dopóki ktoś ich nie **zmigruje**.

## Rekordy

Rekord to jeden element katalogu: jeden produkt, jedna kategoria. Jest tworzony z bieżącej wersji schematu i pozostaje do niej przypięty aż do migracji.

Oprócz atrybutów każdy rekord ma **tagi systemowe** i **metadane systemowe** na potrzeby automatyzacji, na przykład tag `needs-review` ustawiany przez przepływ pracy.

## Konteksty

Kontekst to miejsce, w którym wartości mogą się różnić. Konteksty sprzedawcy to:

```text
default
├── PL
│   ├── PL-web
│   └── PL-marketplace
└── DE
    └── DE-web
```

Atrybut `title` produktu jest zapisany w `default` po angielsku i nadpisany w `PL` po polsku, a w `DE` po niemiecku. `PL-web` nie ma własnego tytułu, więc **dziedziczy** polski tytuł z `PL`.

Każdy atrybut decyduje, czy dziedziczy wartości (`context_fallback`) i czy można go nadpisać poza `default` (`context_editable`). SKU jest ustawiane tylko w `default`, a baner promocyjny w `PL-web` nie przenika do innych kanałów.

## Relacje

Atrybut relacji łączy rekord z innymi. `product.categories` wskazuje na rekordy `category`, a `category.parent` łączy kategorię z kategorią nadrzędną, tworząc drzewo.

Relacje mogą być jednokrotnego wyboru (`cardinality: one`) lub wielokrotnego wyboru i, jak każda inna wartość, mogą różnić się zależnie od kontekstu.

Klasyfikacje takie jak kategorie, marki i materiały są rekordami, więc każda z nich ma własną tożsamość, nazwę, którą można przetłumaczyć, i miejsce w hierarchii.

## Publikacja

Sprzedawca włącza `PL-web`, `PL-marketplace` i `DE-web` jako **kanały publikacji**. Specjalista ds. asortymentu przegląda produkt i **publikuje** go w `PL-web`. Eksport CSV dla `PL-web` zawiera tylko opublikowane produkty.

Jeśli ktokolwiek później edytuje produkt, Attricat wycofuje publikację, dopóki ktoś nie przejrzy produktu i nie opublikuje go ponownie.

## Walidacja

Serwer waliduje każdy zapis, sprawdzając:

- typ atrybutu (liczba musi być liczbą);
- `value_schema` atrybutu (cena nie może być ujemna);
- `record_schema` schematu (produkt w promocji musi mieć cenę promocyjną).

Sprawdza przy tym każdy kontekst, którego dotyczy zmiana, i odrzuca całą zmianę, jeśli którykolwiek z nich stałby się nieprawidłowy.

## Historia i audyt

Attricat zapisuje, kto wprowadził każdą zmianę, kiedy i przez co: aplikację webową, token API, przepływ pracy, rozszerzenie lub agenta. Poprzednie wartości przechowuje domyślnie przez 90 dni i możesz je przywrócić.

## Automatyzacja

- **Reguły** sprawdzają rekordy i zapisują ustalenia, na przykład „produkt nie ma tytułu”. Nigdy nie zmieniają danych.
- **Przepływy pracy** reagują na zdarzenia, tagując rekord lub zapisując wartość.
- **Rozszerzenia** uruchamiają kod w piaskownicy, aby integrować inne systemy, dodawać elementy interfejsu, obliczać wartości oraz importować lub eksportować dane.
- **Agenci** odpowiadają na pytania o katalog i proponują zmiany, z których każda czeka na zatwierdzenie przez człowieka.

## Dostęp

Użytkownicy otrzymują **role** (`owner`, `admin`, `editor`, `viewer` lub role niestandardowe). Rolę można przyznać dla całego obszaru roboczego albo ograniczyć do jednego schematu, jednego rekordu lub jednej gałęzi drzewa kontekstów. Niemiecki zespół sprzedawcy ma rolę edytora tylko w poddrzewie `DE`.
