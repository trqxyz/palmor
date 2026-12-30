#pragma once
#include <QAbstractTableModel>
#include <QtQml/qqmlregistration.h>
#include <vector>

/// The 10,000 rows of the table
class Rows : public QAbstractTableModel {
    Q_OBJECT
    QML_ELEMENT
public:
    enum { Changed = Qt::UserRole };

    explicit Rows(QObject *parent = nullptr) : QAbstractTableModel(parent) {
        for (int i = 0; i < 10000; i++)
            rows.push_back({QString::number(i), QStringLiteral("Item %1").arg(i), number(i, 0),
                            i % 3 ? QStringLiteral("ready") : QStringLiteral("waiting"), false});
    }
    int rowCount(const QModelIndex & = {}) const override { return int(rows.size()); }
    int columnCount(const QModelIndex & = {}) const override { return 4; }
    QVariant data(const QModelIndex &index, int role) const override {
        const Row &row = rows[index.row()];
        if (role == Changed)
            return row.changed;
        if (role != Qt::DisplayRole)
            return {};
        switch (index.column()) {
        case 0: return row.number;
        case 1: return row.name;
        case 2: return row.value;
        default: return row.state;
        }
    }
    QHash<int, QByteArray> roleNames() const override {
        return {{Qt::DisplayRole, "display"}, {Changed, "changed"}};
    }
    Q_INVOKABLE void update() {
        n++;
        for (int i = n % 10; i < int(rows.size()); i += 10) {
            rows[i].value = number(i, n);
            rows[i].changed = !rows[i].changed;
            emit dataChanged(index(i, 0), index(i, 3));
        }
    }

private:
    struct Row {
        QString number, name, value, state;
        bool changed;
    };
    static QString number(int i, int n) { return QString::number((i * 37 + n) % 1000 / 10.0); }
    std::vector<Row> rows;
    int n = 0;
};
