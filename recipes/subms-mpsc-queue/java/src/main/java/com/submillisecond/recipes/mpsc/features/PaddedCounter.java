package com.submillisecond.recipes.mpsc.features;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;

// The JVM lays out superclass fields before subclass fields, so the counter
// lands between two 128-byte runs of padding. Padding declared in one class
// can be reordered by the JVM; the hierarchy cannot. The JCTools layout.

abstract class CounterPadLeft {
    long p00, p01, p02, p03, p04, p05, p06, p07;
    long p08, p09, p10, p11, p12, p13, p14, p15;
}

abstract class CounterWord extends CounterPadLeft {
    static final VarHandle VALUE;

    static {
        try {
            VALUE = MethodHandles.lookup().findVarHandle(CounterWord.class, "value", long.class);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    volatile long value;
}

/** A long on a 128-byte run of its own, for counters several threads CAS. */
final class PaddedCounter extends CounterWord {
    long q00, q01, q02, q03, q04, q05, q06, q07;
    long q08, q09, q10, q11, q12, q13, q14, q15;

    long get() {
        return value;
    }

    boolean compareAndSet(long expected, long next) {
        return VALUE.compareAndSet(this, expected, next);
    }

    void increment() {
        VALUE.getAndAdd(this, 1L);
    }
}
