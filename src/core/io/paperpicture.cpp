#include "io/paperpicture.h"

namespace brulion::io {

namespace {

PicturePreparer &preparer()
{
    static PicturePreparer p;
    return p;
}

} // namespace

void setPicturePreparer(PicturePreparer p)
{
    preparer() = std::move(p);
}

const PicturePreparer &picturePreparer()
{
    return preparer();
}

} // namespace brulion::io
